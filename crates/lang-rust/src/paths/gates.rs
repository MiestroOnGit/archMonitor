//! Code that only a test build compiles, such as `#[cfg(test)] mod tests`.

use super::named_children;
use extract_common::{node_text, Node};

/// The children of `node`, each with whether its attributes limit it to tests.
pub(crate) fn gated_children<'a>(node: Node<'a>, source: &str) -> Vec<(Node<'a>, bool)> {
    // This runs for every node of a file. Many are leaves, and few have attributes.
    if node.child_count() == 0 {
        return Vec::new();
    }
    let mut found = Vec::with_capacity(node.child_count() as usize);
    let mut has_attribute = false;
    for child in node.children(&mut node.walk()) {
        has_attribute |= is_attribute(child);
        found.push((child, false));
    }
    if !has_attribute {
        return found;
    }
    // The grammar puts the attributes of these inside them.
    let holds_its_own = matches!(node.kind(), "match_arm" | "field_initializer");
    let mut gates = found.iter().filter(|(child, _)| is_gate(*child, source));
    if gates.any(|(gate, _)| holds_its_own || gate.kind() == "inner_attribute_item") {
        found.iter_mut().for_each(|(_, gated)| *gated = true);
        return found;
    }
    let mut item_start = 0;
    for at in 0..found.len() {
        if is_before_item(found[at].0) {
            continue;
        }
        let item = &mut found[item_start..=at];
        if item.iter().any(|(part, _)| is_gate(*part, source)) {
            item.iter_mut().for_each(|(_, gated)| *gated = true);
        }
        item_start = at + 1;
    }
    found
}

fn is_attribute(node: Node<'_>) -> bool {
    matches!(node.kind(), "attribute_item" | "inner_attribute_item")
}

fn is_before_item(node: Node<'_>) -> bool {
    matches!(
        node.kind(),
        "attribute_item" | "line_comment" | "block_comment"
    )
}

/// `#[cfg(test)]`, or `#[test]` and `#[tokio::test]`, which imply it.
fn is_gate(node: Node<'_>, source: &str) -> bool {
    if !is_attribute(node) {
        return false;
    }
    let attribute = named_children(node).into_iter().next();
    let Some(attribute) = attribute.filter(|it| it.kind() == "attribute") else {
        return false;
    };
    let parts = named_children(attribute);
    let Some(path) = parts.first().map(|path| node_text(*path, source)) else {
        return false;
    };
    match path.rsplit("::").next().map(str::trim) {
        Some("test" | "bench") => true,
        Some("cfg") => parts
            .get(1)
            .is_some_and(|tree| need_test(*tree, source).contains(&true)),
        _ => false,
    }
}

/// For each predicate in a list, whether it can only hold in a test build.
/// `any(test, feature = "mocks")` can hold in others, too.
fn need_test(list: Node<'_>, source: &str) -> Vec<bool> {
    let tokens = named_children(list);
    let predicates = tokens.iter().enumerate().filter_map(|(at, token)| {
        let name = (token.kind() == "identifier").then(|| node_text(*token, source))?;
        let inner = tokens
            .get(at + 1)
            .filter(|next| next.kind() == "token_tree");
        let inner = inner.map(|list| need_test(*list, source));
        Some(match (name, inner) {
            ("test", None) => true,
            ("all", Some(inner)) => inner.contains(&true),
            ("any", Some(inner)) => !inner.is_empty() && !inner.contains(&false),
            _ => false,
        })
    });
    predicates.collect()
}

#[cfg(test)]
mod tests {
    use super::gated_children;
    use extract_common::{node_text, parse_source};

    /// The items of `source` that only a test build compiles.
    fn gated(source: &str) -> Vec<&str> {
        let tree = parse_source(tree_sitter_rust::LANGUAGE.into(), source).unwrap();
        gated_children(tree.root_node(), source)
            .into_iter()
            .filter(|(node, gated)| *gated && node.kind().ends_with("_item"))
            .filter(|(node, _)| !node.kind().contains("attribute"))
            .map(|(node, _)| node_text(node, source))
            .collect()
    }

    #[test]
    fn attributes_that_need_a_test_build_are_gates() {
        for attribute in [
            "#[cfg(test)]",
            "#[cfg(test,)]",
            "#[cfg(all(test, not(miri)))]",
            "#[cfg(all(unix, all(feature = \"std\", test)))]",
            "#[cfg(any(test, all(test, unix)))]",
            "#[path = \"a.rs\"] #[cfg(test)]",
            "#[cfg(test)] /* why */ #[allow(unused)]",
            "#[test]",
            "#[tokio::test(flavor = \"current_thread\")]",
        ] {
            let source = format!("{attribute}\nfn a() {{}}\nfn b() {{}}\n");
            assert_eq!(gated(&source), ["fn a() {}"], "{attribute}");
        }
        assert_eq!(gated("#![cfg(test)]\nfn a() {}\n"), ["fn a() {}"]);
    }

    #[test]
    fn other_attributes_leave_an_item_in_production() {
        for attribute in [
            "#[cfg(not(test))]",
            "#[cfg(any(test, feature = \"mocks\"))]",
            "#[cfg(all(unix, not(test)))]",
            "#[cfg(any())]",
            "#[cfg(feature = \"test\")]",
            "#[cfg_attr(test, derive(Debug))]",
            "#[doc = \"#[cfg(test)]\"]",
            "#[allow(test)]",
        ] {
            let source = format!("{attribute}\nfn a() {{}}\n");
            assert!(gated(&source).is_empty(), "{attribute}");
        }
    }
}

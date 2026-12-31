//! Exact direct callees. Keep the source spelling separately for test pairing.
use super::{callee_text, compact, names, node_text, Body, CALL_KINDS};
use archmonitor_plugin_api::SourceFile;
use std::ops::Range;
use tree_sitter::Node;

pub(super) struct Occurrence {
    pub name: String,
    pub bytes: Range<usize>,
    pub assertion: Option<usize>,
    pub on_self: bool,
}

pub(super) fn possible_helper(node: Node<'_>, source: &str, body: &mut Body) {
    if !CALL_KINDS.contains(&node.kind()) {
        return;
    }
    let callee = callee_text(node, source);
    if names::last_name(&callee).is_some_and(names::is_assertion_name) {
        record(node, source, &callee, body, Some(body.assertions.len()));
    }
}

pub(super) fn record(
    node: Node<'_>,
    source: &str,
    callee: &str,
    body: &mut Body,
    assertion: Option<usize>,
) {
    let Some(name) = names::last_name(callee) else {
        return;
    };
    if assertion.is_none() {
        body.calls.push(name.to_string());
    }
    if node.kind() == "macro_invocation" {
        return;
    }
    let function = node
        .child_by_field_name("name")
        .or_else(|| node.child_by_field_name("function"))
        .or_else(|| node.named_child(0));
    let Some(function) = function else { return };
    let Some(token) = direct_token(function) else {
        return;
    };
    if node_text(token, source) != name {
        return;
    }
    body.sites.push(Occurrence {
        name: name.to_string(),
        bytes: token.byte_range(),
        assertion,
        on_self: matches!(callee.strip_suffix(name), Some("self." | "this.")),
    });
}

fn direct_token(mut node: Node<'_>) -> Option<Node<'_>> {
    loop {
        match node.kind() {
            "identifier" | "simple_identifier" | "field_identifier" | "property_identifier" => {
                return Some(node)
            }
            "member_expression"
            | "field_expression"
            | "member_access_expression"
            | "selector_expression"
            | "attribute"
            | "navigation_expression"
            | "navigation_suffix"
            | "scoped_identifier"
            | "qualified_identifier" => {
                node = node.named_child(node.named_child_count().checked_sub(1)? as u32)?;
            }
            _ => return None,
        }
    }
}

pub(in crate::functions) fn declaration(
    node: Node<'_>,
    file: &SourceFile,
) -> Option<(Range<usize>, String)> {
    let declarator = node.child_by_field_name("declarator").unwrap_or(node);
    let name = declarator
        .child_by_field_name("name")
        .or_else(|| declarator.child_by_field_name("declarator"))
        .or_else(|| binding(node))?;
    let name = direct_token(name)?;
    let params = declarator
        .child_by_field_name("parameters")
        .or_else(|| declarator.child_by_field_name("parameter"))
        .or_else(|| {
            let mut cursor = node.walk();
            let params = node
                .named_children(&mut cursor)
                .find(|child| child.kind() == "function_value_parameters");
            params
        })?;
    let receiver = node
        .child_by_field_name("receiver")
        .map_or("", |n| node_text(n, &file.contents));
    let signature = compact(&format!("{receiver}{}", node_text(params, &file.contents)));
    Some((name.byte_range(), signature))
}

fn binding(node: Node<'_>) -> Option<Node<'_>> {
    let parent = node.parent()?;
    match parent.kind() {
        "variable_declarator" | "var_spec" | "const_item" | "static_item" => {
            parent.child_by_field_name("name")
        }
        "let_declaration" => parent.child_by_field_name("pattern"),
        _ => None,
    }
}

/// In Rust an assertion macro has a token tree instead of parsed expressions.
/// A call still has a real identifier immediately followed by its argument group.
pub(super) fn macro_argument(node: Node<'_>, source: &str, body: &mut Body) {
    if !node.parent().is_some_and(|p| p.kind() == "token_tree") {
        return;
    }
    let Some(args) = node.next_sibling() else {
        return;
    };
    if node.end_byte() != args.start_byte()
        || args.kind() != "token_tree"
        || !node_text(args, source).starts_with('(')
    {
        return;
    }
    body.sites.push(Occurrence {
        name: node_text(node, source).to_owned(),
        bytes: node.byte_range(),
        assertion: None,
        on_self: false,
    });
}

#[cfg(test)]
mod tests {
    use super::super::{extract_tests, FunctionSyntax, TestStyle};
    use crate::ts::parse_source;
    use archmonitor_plugin_api::{LanguageId, SourceFile, TestFact};

    fn extract(text: &str, rust: bool) -> Vec<TestFact> {
        let (language, grammar, style, kind) = if rust {
            (
                LanguageId::rust(),
                tree_sitter_rust::LANGUAGE,
                TestStyle::Attribute,
                "function_item",
            )
        } else {
            (
                LanguageId::python(),
                tree_sitter_python::LANGUAGE,
                TestStyle::Name("test_"),
                "function_definition",
            )
        };
        let file = SourceFile {
            path: "test".into(),
            relative_path: "test".into(),
            language,
            contents: text.to_string(),
        };
        let syntax = FunctionSyntax {
            function_kinds: if rust {
                &["function_item"]
            } else {
                &["function_definition"]
            },
            outermost_kinds: &[],
            nest_kinds: &[],
            decision_kinds: &[],
            branch_kinds: &[],
            branch_group_kinds: &[],
            catch_kinds: &[],
            ternary_kinds: &[],
            try_kinds: &[],
            boolean_kinds: &[],
        };
        let tree = parse_source(grammar.into(), text).unwrap();
        assert!(tree.root_node().to_sexp().contains(kind));
        extract_tests(&file, &tree, &syntax, style)
    }

    #[test]
    fn preserves_duplicate_token_ranges_and_source_assertions() {
        let text = "def test_pay():
    α.verify()
    α.pay()
    β.pay()
    table[key]()
";
        let fact = &extract(text, false)[0];
        let tokens = fact
            .call_sites
            .iter()
            .map(|site| &text[site.bytes.clone()])
            .collect::<Vec<_>>();
        assert_eq!(tokens, ["verify", "pay", "pay"]);
        assert_eq!(fact.call_sites[0].assertion, Some(0));
        assert_eq!(fact.assertions.len(), 1);
        assert_eq!(
            fact.calls
                .iter()
                .filter(|name| name.as_str() == "pay")
                .count(),
            1
        );
        let json = serde_json::to_value(fact).unwrap();
        assert!(json.get("declaration").is_none() && json.get("call_sites").is_none());
    }

    #[test]
    fn rust_macro_arguments_require_a_real_token() {
        let text = r#"#[test] fn test_pay() { assert_eq!(shop::total(), "fake()"); }"#;
        let fact = &extract(text, true)[0];
        let tokens = fact
            .call_sites
            .iter()
            .map(|site| &text[site.bytes.clone()])
            .collect::<Vec<_>>();
        assert_eq!(tokens, ["total"]);
    }
}

//! Conditional compilation outside macros. The normal walker already identifies tests.
use archmonitor_plugin_api::{BuildRegion, Condition, SourceFile};
use extract_common::{node_text, parse_source, walk_named, Node};

pub(crate) fn regions(file: &SourceFile) -> Vec<BuildRegion> {
    let source = &file.contents;
    if !source.contains("cfg") {
        return vec![];
    }
    let grammar = tree_sitter_rust::LANGUAGE.into();
    let Ok(tree) = parse_source(grammar, source) else {
        return vec![];
    };
    let mut regions = Vec::new();
    walk_named(tree.root_node(), &mut |node| {
        if !matches!(node.kind(), "attribute_item" | "inner_attribute_item") {
            return;
        }
        let Some(attribute) = node.named_child(0) else {
            return;
        };
        let text = node_text(attribute, source);
        if let Some(condition) = gate(text) {
            if let Some(item) = attached_to(node) {
                let range = node.start_byte()..item.end_byte();
                regions.push(BuildRegion { range, condition });
            }
        }
    });
    regions
}

fn attached_to(node: Node<'_>) -> Option<Node<'_>> {
    if node.kind() == "inner_attribute_item" {
        return node.parent();
    }
    let mut next = node.next_named_sibling()?;
    while matches!(
        next.kind(),
        "attribute_item" | "line_comment" | "block_comment"
    ) {
        next = next.next_named_sibling()?;
    }
    Some(next)
}

fn gate(text: &str) -> Option<Condition> {
    let (key, text) = text.split_once('(')?;
    let inside = text.strip_suffix(')')?;
    let atom = |expr: &str| predicate(expr.trim(), 0);
    match key.trim() {
        "cfg" if inside.trim().trim_end_matches(',') == "test" => None,
        "cfg" => Some(atom(inside.trim_end_matches(','))),
        "cfg_attr" => {
            let args = arguments(inside);
            let (guard, rest) = args.split_first()?;
            let tests: Vec<_> = rest.iter().filter_map(|s| gate(s.trim())).collect();
            if !tests.is_empty() {
                Some(Condition::Any(vec![
                    atom(guard).inverted(),
                    Condition::All(tests),
                ]))
            } else if rest.iter().any(|it| it.trim().starts_with("path")) {
                Some(Condition::Unknown(text.to_string()))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn arguments(text: &str) -> Vec<&str> {
    let mut nesting = 0usize;
    let mut quote = false;
    text.split(|c| {
        if c == '"' {
            quote = !quote;
        }
        if quote {
            return false;
        }
        match c {
            '(' => nesting += 1,
            ')' => nesting = nesting.saturating_sub(1),
            ',' => return nesting == 0,
            _ => {}
        }
        false
    })
    .filter(|s| !s.trim().is_empty())
    .map(str::trim)
    .collect()
}

pub(crate) fn predicate(text: &str, depth: u8) -> Condition {
    let unknown = || Condition::Unknown(text.to_string());
    if depth > 64 {
        return unknown();
    }
    if let Some((kind, inner)) = text.split_once('(') {
        let Some(inside) = inner.strip_suffix(')') else {
            return unknown();
        };
        let items = arguments(inside)
            .into_iter()
            .map(|arg| predicate(arg, depth + 1));
        let mut terms: Vec<_> = items.collect();
        return match kind.trim() {
            "all" => Condition::All(terms),
            "any" => Condition::Any(terms),
            "not" if terms.len() == 1 => terms.remove(0).inverted(),
            _ => unknown(),
        };
    }
    if let Some((key, value)) = text.split_once('=') {
        let Some(value) = value
            .trim()
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
        else {
            return unknown();
        };
        return match key.trim() {
            "feature" => Condition::Flag(format!("feature:{value}")),
            "target_os" | "target_arch" | "target_family" | "target_env" => {
                Condition::equals(key.trim(), value)
            }
            _ => unknown(),
        };
    }
    match text {
        "unix" | "windows" => Condition::equals("target_family", text),
        "true" => Condition::always(true),
        "false" => Condition::always(false),
        name if name.chars().all(|c| c.is_alphanumeric() || c == '_') => {
            Condition::Flag(format!("symbol:{name}"))
        }
        _ => unknown(),
    }
}

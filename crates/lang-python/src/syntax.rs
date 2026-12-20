use extract_common::node_text;
use std::collections::HashMap;
use tree_sitter::Node;

pub(crate) fn definition_node(node: Node<'_>) -> Node<'_> {
    if node.kind() == "decorated_definition" {
        node.child_by_field_name("definition").unwrap_or(node)
    } else {
        node
    }
}

pub(crate) fn function_name(node: Node<'_>, source: &str) -> String {
    node.child_by_field_name("name")
        .map(|name| node_text(name, source).to_string())
        .unwrap_or_default()
}

pub(crate) fn function_is_abstractmethod(node: Node<'_>, source: &str) -> bool {
    if node.kind() != "decorated_definition" {
        return false;
    }
    let mut cursor = node.walk();
    let found = node.children(&mut cursor).any(|child| {
        child.kind() == "decorator" && node_text(child, source).contains("abstractmethod")
    });
    found
}

pub(crate) fn parameter_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "identifier" => Some(node_text(node, source).to_string()),
        "default_parameter" | "typed_default_parameter" => node
            .child_by_field_name("name")
            .map(|name| node_text(name, source).to_string()),
        "typed_parameter" => typed_parameter_name(node, source),
        "list_splat_pattern" | "dictionary_splat_pattern" => splat_name(node, source),
        _ => None,
    }
}

fn typed_parameter_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        if child.kind() == "identifier" {
            return Some(node_text(child, source).to_string());
        }
        if child.kind() == "list_splat_pattern" || child.kind() == "dictionary_splat_pattern" {
            return splat_name(child, source);
        }
    }
    None
}

fn splat_name(node: Node<'_>, source: &str) -> Option<String> {
    let mut cursor = node.walk();
    let name = node
        .named_children(&mut cursor)
        .find(|child| child.kind() == "identifier")
        .map(|child| node_text(child, source).to_string());
    name
}

pub(crate) fn collect_bases(
    supers: Node<'_>,
    source: &str,
    bases: &mut Vec<String>,
    metaclass_contract: &mut bool,
) {
    let mut cursor = supers.walk();
    for child in supers.named_children(&mut cursor) {
        if child.kind() == "keyword_argument" {
            record_metaclass(child, source, metaclass_contract);
            continue;
        }
        let text = base_text(child, source);
        if !text.is_empty() {
            bases.push(text);
        }
    }
}

fn record_metaclass(child: Node<'_>, source: &str, metaclass_contract: &mut bool) {
    let name = child
        .child_by_field_name("name")
        .map(|n| node_text(n, source))
        .unwrap_or("");
    if name != "metaclass" {
        return;
    }
    let Some(value) = child.child_by_field_name("value") else {
        return;
    };
    if is_abcmeta_name(&base_text(value, source)) {
        *metaclass_contract = true;
    }
}

fn base_text(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "identifier" | "attribute" | "dotted_name" => node_text(node, source).to_string(),
        "subscript" => node
            .child_by_field_name("value")
            .map(|value| base_text(value, source))
            .unwrap_or_else(|| node_text(node, source).to_string()),
        "call" => node
            .child_by_field_name("function")
            .map(|func| base_text(func, source))
            .unwrap_or_default(),
        _ => node_text(node, source).to_string(),
    }
}

fn is_abcmeta_name(name: &str) -> bool {
    matches!(name, "ABCMeta" | "abc.ABCMeta" | "typing.ABCMeta") || name.ends_with(".ABCMeta")
}

pub(crate) fn is_contract_base(base: &str, aliases: &HashMap<String, String>) -> bool {
    let resolved = resolve_alias(base, aliases);
    is_abc_or_protocol(&resolved) || is_abc_or_protocol(base)
}

pub(crate) fn is_protocol_base(base: &str, aliases: &HashMap<String, String>) -> bool {
    let resolved = resolve_alias(base, aliases);
    is_protocol_name(&resolved) || is_protocol_name(base)
}

fn is_protocol_name(name: &str) -> bool {
    matches!(
        name,
        "Protocol" | "typing.Protocol" | "typing_extensions.Protocol"
    ) || name.ends_with(".Protocol")
}

pub(crate) fn resolve_alias(name: &str, aliases: &HashMap<String, String>) -> String {
    if let Some(mapped) = aliases.get(name) {
        return mapped.clone();
    }
    if let Some((head, tail)) = name.split_once('.') {
        if let Some(mapped) = aliases.get(head) {
            return format!("{mapped}.{tail}");
        }
    }
    name.to_string()
}

fn is_abc_or_protocol(name: &str) -> bool {
    matches!(
        name,
        "ABC"
            | "abc.ABC"
            | "Protocol"
            | "typing.Protocol"
            | "typing_extensions.Protocol"
            | "ABCMeta"
            | "abc.ABCMeta"
    ) || name.ends_with(".ABC")
        || name.ends_with(".Protocol")
        || name.ends_with(".ABCMeta")
}

pub(crate) fn import_name_and_alias(node: Node<'_>, source: &str) -> (String, String) {
    if node.kind() == "aliased_import" {
        let name = node
            .child_by_field_name("name")
            .map(|n| node_text(n, source).to_string())
            .unwrap_or_default();
        let alias = node
            .child_by_field_name("alias")
            .map(|n| node_text(n, source).to_string())
            .unwrap_or_else(|| name.clone());
        (name, alias)
    } else {
        let name = node_text(node, source).to_string();
        let alias = name.split('.').next().unwrap_or(&name).to_string();
        (name, alias)
    }
}

pub(crate) fn parse_from_module(node: Node<'_>, source: &str) -> (usize, String) {
    if node.kind() == "relative_import" {
        let text = node_text(node, source);
        let level = text.chars().take_while(|ch| *ch == '.').count();
        let module = text.trim_start_matches('.').to_string();
        (level, module)
    } else {
        (0, node_text(node, source).to_string())
    }
}

pub(crate) fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

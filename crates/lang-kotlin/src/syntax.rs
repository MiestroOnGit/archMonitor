//! Small readers for tree-sitter-kotlin nodes.

use extract_common::node_text;
use tree_sitter::Node;

pub(crate) fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

pub(crate) fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

pub(crate) fn child_of_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    named_children(node)
        .into_iter()
        .find(|child| child.kind() == kind)
}

/// Whether the declaration starts with a keyword such as `interface`.
pub(crate) fn has_keyword(node: Node<'_>, keyword: &str) -> bool {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .any(|child| child.kind() == keyword);
    found
}

pub(crate) fn has_modifier(node: Node<'_>, modifier: &str, source: &str) -> bool {
    modifiers(node)
        .iter()
        .any(|item| node_text(*item, source) == modifier)
}

fn modifiers(node: Node<'_>) -> Vec<Node<'_>> {
    child_of_kind(node, "modifiers")
        .map(named_children)
        .unwrap_or_default()
}

pub(crate) fn joined_identifiers(node: Node<'_>, source: &str) -> String {
    let parts: Vec<&str> = named_children(node)
        .into_iter()
        .filter(|child| child.kind() == "identifier")
        .map(|child| node_text(child, source).trim_matches('`'))
        .collect();
    parts.join(".")
}

pub(crate) fn qualify(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_string()
    } else {
        format!("{scope}.{name}")
    }
}

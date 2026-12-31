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

/// Simple names of the annotations on a declaration.
pub(crate) fn annotation_names(node: Node<'_>, source: &str) -> Vec<String> {
    modifiers(node)
        .into_iter()
        .filter(|item| item.kind() == "annotation")
        .filter_map(|item| find_kind(item, "user_type"))
        .filter_map(|ty| type_name(ty, source))
        .filter_map(|name| name.rsplit('.').next().map(str::to_string))
        .collect()
}

fn modifiers(node: Node<'_>) -> Vec<Node<'_>> {
    child_of_kind(node, "modifiers")
        .map(named_children)
        .unwrap_or_default()
}

fn find_kind<'a>(node: Node<'a>, kind: &str) -> Option<Node<'a>> {
    if node.kind() == kind {
        return Some(node);
    }
    named_children(node)
        .into_iter()
        .find_map(|child| find_kind(child, kind))
}

/// The dotted name of a type, without type arguments or `?`.
pub(crate) fn type_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "user_type" | "qualified_identifier" => Some(joined_identifiers(node, source)),
        "nullable_type" | "parenthesized_type" => named_children(node)
            .into_iter()
            .find_map(|child| type_name(child, source)),
        _ => None,
    }
}

/// The final name in a dotted import or supertype, before any type arguments.
pub(crate) fn last_identifier(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "user_type" | "qualified_identifier" => named_children(node)
            .into_iter()
            .rev()
            .find(|child| child.kind() == "identifier"),
        "nullable_type" | "parenthesized_type" => {
            named_children(node).into_iter().find_map(last_identifier)
        }
        _ => None,
    }
}

pub(crate) fn joined_identifiers(node: Node<'_>, source: &str) -> String {
    let parts: Vec<&str> = named_children(node)
        .into_iter()
        .filter(|child| child.kind() == "identifier")
        .map(|child| node_text(child, source).trim_matches('`'))
        .collect();
    parts.join(".")
}

/// `a.b.c` when a navigation chain holds nothing but names.
pub(crate) fn navigation_name(node: Node<'_>, source: &str) -> Option<String> {
    if node.kind() == "identifier" {
        return Some(node_text(node, source).trim_matches('`').to_string());
    }
    if node.kind() != "navigation_expression" {
        return None;
    }
    let parts: Option<Vec<String>> = named_children(node)
        .into_iter()
        .map(|child| navigation_name(child, source))
        .collect();
    parts.map(|parts| parts.join("."))
}

pub(crate) fn qualify(scope: &str, name: &str) -> String {
    if scope.is_empty() {
        name.to_string()
    } else {
        format!("{scope}.{name}")
    }
}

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

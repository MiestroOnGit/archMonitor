//! Heritage clauses of TypeScript types.

use crate::pending::{PendingFacts, PendingImpl, WalkCtx};
use crate::syntax::{children, last_segment, line_of, named_children};
use archmonitor_plugin_api::TypeId;
use extract_common::node_text;
use tree_sitter::Node;

pub(crate) fn collect_heritage(
    node: Node<'_>,
    source: &str,
    implementor: &TypeId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    for child in children(node) {
        match child.kind() {
            "class_heritage" => collect_heritage(child, source, implementor, ctx, pending),
            _ => record_heritage_clause(child, source, implementor, ctx, pending),
        }
    }
}

fn record_heritage_clause(
    clause: Node<'_>,
    source: &str,
    implementor: &TypeId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if !matches!(
        clause.kind(),
        "implements_clause" | "extends_clause" | "extends_type_clause"
    ) {
        return;
    }
    for name in heritage_names(clause, source) {
        pending.implementations.push(PendingImpl {
            implementor: implementor.clone(),
            contract_name: name,
            file: ctx.file.clone(),
            line: line_of(clause),
        });
    }
}

fn heritage_names(node: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for child in named_children(node) {
        // `extends Mixin(Base)` ends up below `Base`.
        if let Some(arguments) = child.child_by_field_name("arguments") {
            names.extend(heritage_names(arguments, source));
        } else if let Some(name) = type_ref_name(child, source) {
            names.push(name);
        }
    }
    names
}

pub(crate) fn type_ref_name(node: Node<'_>, source: &str) -> Option<String> {
    match node.kind() {
        "type_identifier" | "identifier" | "nested_type_identifier" | "nested_identifier" => {
            Some(last_segment(node_text(node, source)))
        }
        "generic_type" => node
            .child_by_field_name("name")
            .and_then(|name| type_ref_name(name, source)),
        "member_expression" => node
            .child_by_field_name("property")
            .map(|property| node_text(property, source).to_string()),
        _ => fallback_type_ref_name(node, source),
    }
}

fn fallback_type_ref_name(node: Node<'_>, source: &str) -> Option<String> {
    let text = node_text(node, source);
    if text.is_empty() {
        None
    } else {
        Some(last_segment(text.split('<').next().unwrap_or(text)))
    }
}

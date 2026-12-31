//! Heritage clauses of TypeScript types.

use crate::pending::{PendingFacts, PendingImpl, WalkCtx};
use crate::syntax::{children, last_segment, line_of, named_children};
use archmonitor_plugin_api::{Site, TypeId};
use extract_common::node_text;
use tree_sitter::Node;

pub(crate) fn collect_heritage(
    node: Node<'_>,
    source: &str,
    implementor: &TypeId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if let Some(name) = node.child_by_field_name("name") {
        if let Some(site) = ctx.site(name.byte_range()) {
            pending.declarations.push((site, implementor.clone()));
        }
    }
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
    for (contract_name, contract_site) in heritage_names(clause, source, ctx) {
        pending.implementations.push(PendingImpl {
            implementor: implementor.clone(),
            contract_name,
            contract_site,
            file: ctx.file.clone(),
            line: line_of(clause),
        });
    }
}

fn heritage_names(node: Node<'_>, source: &str, ctx: &WalkCtx) -> Vec<(String, Option<Site>)> {
    let mut names = Vec::new();
    for child in named_children(node) {
        // `extends Mixin(Base)` ends up below `Base`.
        if let Some(arguments) = child.child_by_field_name("arguments") {
            names.extend(heritage_names(arguments, source, ctx));
        } else if let Some(name) = type_ref(child, source, ctx) {
            names.push(name);
        }
    }
    names
}

/// In `api.Store<Order>`, only `Store` refers to the contract.
pub(crate) fn type_ref(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
) -> Option<(String, Option<Site>)> {
    let token = match node.kind() {
        "type_identifier" | "identifier" => node,
        "generic_type" => return type_ref(node.child_by_field_name("name")?, source, ctx),
        "nested_type_identifier" => node.child_by_field_name("name")?,
        "nested_identifier" | "member_expression" => node.child_by_field_name("property")?,
        _ => return fallback_type_ref_name(node, source).map(|name| (name, None)),
    };
    Some((
        node_text(node, source).to_string(),
        ctx.site(token.byte_range()),
    ))
}

fn fallback_type_ref_name(node: Node<'_>, source: &str) -> Option<String> {
    let name = last_segment(node_text(node, source).split('<').next()?);
    (!name.is_empty()).then_some(name)
}

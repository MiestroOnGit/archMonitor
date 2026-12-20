//! Heritage clauses and constructor injection for TypeScript types.

use crate::pending::{PendingFacts, PendingImpl, WalkCtx};
use crate::syntax::{children, last_segment, line_of, named_children};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, TypeId};
use extract_common::node_text;
use tree_sitter::Node;

pub(crate) fn collect_heritage(
    node: Node<'_>,
    source: &str,
    implementor: &TypeId,
    concrete: bool,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    for child in children(node) {
        if child.kind() != "class_heritage" {
            continue;
        }
        collect_heritage_clauses(child, source, implementor, concrete, ctx, pending);
    }
}

fn collect_heritage_clauses(
    node: Node<'_>,
    source: &str,
    implementor: &TypeId,
    concrete: bool,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    for clause in children(node) {
        record_heritage_clause(clause, source, implementor, concrete, ctx, pending);
    }
}

fn record_heritage_clause(
    clause: Node<'_>,
    source: &str,
    implementor: &TypeId,
    concrete: bool,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    if clause.kind() != "implements_clause" && clause.kind() != "extends_clause" {
        return;
    }
    for name in heritage_names(clause, source) {
        pending.implementations.push(PendingImpl {
            implementor: implementor.clone(),
            implementor_concrete: concrete,
            contract_name: name,
            file: ctx.file.clone(),
            line: line_of(clause),
        });
    }
}

fn heritage_names(node: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for child in named_children(node) {
        if let Some(name) = type_ref_name(child, source) {
            names.push(name);
        }
    }
    names
}

fn type_ref_name(node: Node<'_>, source: &str) -> Option<String> {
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

pub(crate) fn maybe_constructor(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let Some(name_node) = node.child_by_field_name("name") else {
        return;
    };
    if node_text(name_node, source) != "constructor" {
        return;
    }
    let Some(type_id) = ctx.parent_type.clone() else {
        return;
    };
    let params = node
        .child_by_field_name("parameters")
        .map(|parameters| constructor_params(parameters, source))
        .unwrap_or_default();
    pending.injections.push(InjectionFact {
        type_id,
        site: InjectionSite::Constructor,
        collaborator_count: params.len() as u32,
        collaborators: params,
        file: ctx.file.clone(),
        line: line_of(node),
    });
}

fn constructor_params(parameters: Node<'_>, source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for child in named_children(parameters) {
        if let Some(name) = constructor_param_name(child, source) {
            names.push(name);
        }
    }
    names
}

fn constructor_param_name(child: Node<'_>, source: &str) -> Option<String> {
    match child.kind() {
        "required_parameter" | "optional_parameter" => patterned_param_name(child, source),
        "identifier" | "rest_pattern" | "assignment_pattern" | "object_pattern"
        | "array_pattern" => Some(node_text(child, source).to_string()),
        _ => None,
    }
}

fn patterned_param_name(child: Node<'_>, source: &str) -> Option<String> {
    let pattern = child
        .child_by_field_name("pattern")
        .or_else(|| child.child_by_field_name("name"))?;
    if pattern.kind() == "this" {
        return None;
    }
    Some(node_text(pattern, source).to_string())
}

use crate::syntax::{
    annotation_names, is_inject_annotation, is_primitive_or_string, line_of, named_children,
    type_node_name,
};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, LanguageFacts, TypeId};
use extract_common::node_text;
use std::path::Path;
use tree_sitter::Node;

pub(crate) fn collect_injections(
    node: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    if node.kind() == "record_declaration" {
        if let Some(parameters) = node.child_by_field_name("parameters") {
            emit_constructor_injection(parameters, type_id, source, file, facts, line_of(node));
        }
    }
    if let Some(body) = node.child_by_field_name("body") {
        collect_injections_from_body(body, type_id, source, file, facts);
    }
}

pub(crate) fn collect_injections_from_body(
    body: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    for child in named_children(body) {
        match child.kind() {
            "constructor_declaration" => {
                emit_constructor_from_member(child, type_id, source, file, facts);
            }
            "field_declaration" => emit_field_injections(child, type_id, source, file, facts),
            "enum_body_declarations" => {
                collect_injections_from_body(child, type_id, source, file, facts);
            }
            _ => {}
        }
    }
}

fn emit_constructor_from_member(
    child: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    if let Some(parameters) = child.child_by_field_name("parameters") {
        emit_constructor_injection(parameters, type_id, source, file, facts, line_of(child));
    }
}

fn emit_constructor_injection(
    parameters: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
    line: u32,
) {
    let mut collaborators = Vec::new();
    for child in named_children(parameters) {
        if child.kind() != "formal_parameter" && child.kind() != "spread_parameter" {
            continue;
        }
        let type_name = parameter_type_name(child, source).unwrap_or_default();
        if type_name.is_empty() || is_primitive_or_string(&type_name) {
            continue;
        }
        collaborators.push(type_name);
    }
    facts.injections.push(InjectionFact {
        type_id: type_id.clone(),
        site: InjectionSite::Constructor,
        collaborator_count: collaborators.len() as u32,
        collaborators,
        file: file.to_path_buf(),
        line,
    });
}

fn emit_field_injections(
    field: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    let injected = annotation_names(field, source)
        .iter()
        .any(|name| is_inject_annotation(name));
    if !injected {
        return;
    }
    let type_name = field
        .child_by_field_name("type")
        .and_then(|ty| type_node_name(ty, source))
        .unwrap_or_default();
    if type_name.is_empty() {
        return;
    }
    let declarators = named_children(field)
        .into_iter()
        .filter(|child| child.kind() == "variable_declarator")
        .count()
        .max(1);
    for _ in 0..declarators {
        facts.injections.push(InjectionFact {
            type_id: type_id.clone(),
            site: InjectionSite::Field,
            collaborator_count: 1,
            collaborators: vec![type_name.clone()],
            file: file.to_path_buf(),
            line: line_of(field),
        });
    }
}

fn parameter_type_name(parameter: Node<'_>, source: &str) -> Option<String> {
    if let Some(ty) = parameter.child_by_field_name("type") {
        return type_node_name(ty, source);
    }
    named_children(parameter)
        .into_iter()
        .find(|child| is_parameter_type_node(child.kind()))
        .and_then(|ty| type_node_name(ty, source))
        .or_else(|| fallback_parameter_type(parameter, source))
}

fn is_parameter_type_node(kind: &str) -> bool {
    matches!(
        kind,
        "type_identifier"
            | "scoped_type_identifier"
            | "generic_type"
            | "integral_type"
            | "floating_point_type"
            | "boolean_type"
            | "array_type"
            | "annotated_type"
    )
}

fn fallback_parameter_type(parameter: Node<'_>, source: &str) -> Option<String> {
    let text = node_text(parameter, source);
    let stripped = crate::syntax::strip_type_syntax(text);
    if stripped.is_empty() {
        None
    } else {
        Some(stripped)
    }
}

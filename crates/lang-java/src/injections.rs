use crate::lombok::generated_constructors;
use crate::syntax::{collaborator_type, is_data_type, is_injected, line_of, named_children};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, LanguageFacts, TypeId};
use std::path::Path;
use tree_sitter::Node;

pub(crate) fn collect_injections(
    node: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    if !is_data_type(node, source) {
        collect_constructors(node, type_id, source, file, facts);
    }
    if let Some(body) = node.child_by_field_name("body") {
        collect_injections_from_body(body, type_id, source, file, facts);
    }
}

fn collect_constructors(
    node: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    for collaborators in generated_constructors(node, source) {
        facts.injections.push(InjectionFact {
            type_id: type_id.clone(),
            site: InjectionSite::Constructor,
            collaborator_count: collaborators.len() as u32,
            collaborators,
            file: file.to_path_buf(),
            line: line_of(node),
        });
    }
    let members = node.child_by_field_name("body").map(named_children);
    for member in members.unwrap_or_default() {
        if member.kind() == "constructor_declaration" {
            emit_constructor_from_member(member, type_id, source, file, facts);
        }
    }
}

/// The fields and methods that a container injects into.
pub(crate) fn collect_injections_from_body(
    body: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    for child in named_children(body) {
        match child.kind() {
            "field_declaration" => emit_field_injections(child, type_id, source, file, facts),
            "method_declaration" => emit_method_injection(child, type_id, source, file, facts),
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
    let collaborators = parameter_collaborators(parameters, source);
    facts.injections.push(InjectionFact {
        type_id: type_id.clone(),
        site: InjectionSite::Constructor,
        collaborator_count: collaborators.len() as u32,
        collaborators,
        file: file.to_path_buf(),
        line,
    });
}

fn parameter_collaborators(parameters: Node<'_>, source: &str) -> Vec<String> {
    named_children(parameters)
        .into_iter()
        .filter(|child| matches!(child.kind(), "formal_parameter" | "spread_parameter"))
        .filter_map(|parameter| parameter_collaborator(parameter, source))
        .collect()
}

/// A setter such as `@Autowired void setRepo(Repo repo)`. Its parameters add to
/// the type like injected fields do.
fn emit_method_injection(
    method: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    if !is_injected(method, source) {
        return;
    }
    let collaborators = method
        .child_by_field_name("parameters")
        .map(|parameters| parameter_collaborators(parameters, source))
        .unwrap_or_default();
    if collaborators.is_empty() {
        return;
    }
    facts.injections.push(InjectionFact {
        type_id: type_id.clone(),
        site: InjectionSite::Field,
        collaborator_count: collaborators.len() as u32,
        collaborators,
        file: file.to_path_buf(),
        line: line_of(method),
    });
}

fn emit_field_injections(
    field: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    if !is_injected(field, source) {
        return;
    }
    let type_name = field
        .child_by_field_name("type")
        .and_then(|ty| collaborator_type(ty, source))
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

fn parameter_collaborator(parameter: Node<'_>, source: &str) -> Option<String> {
    let ty = parameter.child_by_field_name("type").or_else(|| {
        named_children(parameter)
            .into_iter()
            .find(|child| is_parameter_type_node(child.kind()))
    })?;
    collaborator_type(ty, source)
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

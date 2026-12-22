use crate::syntax::{
    attribute_names, child_of_kind, collaborator_type, is_inject_attribute, line_of, named_children,
};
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
    if let Some(parameters) = type_parameter_list(node) {
        emit_constructor_injection(parameters, type_id, source, file, facts, line_of(node));
    }
    if let Some(body) = node.child_by_field_name("body") {
        collect_injections_from_body(body, type_id, source, file, facts);
    }
}

fn type_parameter_list(node: Node<'_>) -> Option<Node<'_>> {
    named_children(node)
        .into_iter()
        .find(|child| child.kind() == "parameter_list")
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
            "property_declaration" => emit_property_injection(child, type_id, source, file, facts),
            "method_declaration" => emit_method_injection(child, type_id, source, file, facts),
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
        .filter(|child| child.kind() == "parameter")
        .filter_map(|parameter| parameter.child_by_field_name("type"))
        .filter_map(|ty| collaborator_type(ty, source))
        .collect()
}

/// A method such as `[Inject] void Construct(Repo repo)`. Its parameters add to
/// the type like injected fields do.
fn emit_method_injection(
    method: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    if !has_inject(method, source) {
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
    if !has_inject(field, source) {
        return;
    }
    let Some(declaration) = child_of_kind(field, "variable_declaration") else {
        return;
    };
    let type_name = declaration
        .child_by_field_name("type")
        .and_then(|ty| collaborator_type(ty, source))
        .unwrap_or_default();
    if type_name.is_empty() {
        return;
    }
    let declarators = named_children(declaration)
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

fn emit_property_injection(
    property: Node<'_>,
    type_id: &TypeId,
    source: &str,
    file: &Path,
    facts: &mut LanguageFacts,
) {
    if !has_inject(property, source) {
        return;
    }
    let type_name = property
        .child_by_field_name("type")
        .and_then(|ty| collaborator_type(ty, source))
        .unwrap_or_default();
    if type_name.is_empty() {
        return;
    }
    facts.injections.push(InjectionFact {
        type_id: type_id.clone(),
        site: InjectionSite::Field,
        collaborator_count: 1,
        collaborators: vec![type_name],
        file: file.to_path_buf(),
        line: line_of(property),
    });
}

fn has_inject(node: Node<'_>, source: &str) -> bool {
    attribute_names(node, source)
        .iter()
        .any(|name| is_inject_attribute(name))
}

//! Constructors that Lombok generates from the fields of a class.

use crate::syntax::{
    annotation_names, collaborator_type, has_modifier, is_injected, named_children,
    simple_annotation_name,
};
use tree_sitter::Node;

/// The collaborators of each constructor that an annotation on `class` generates.
/// `@Data` and `@Value` describe data, so they are left out.
pub(crate) fn generated_constructors(class: Node<'_>, source: &str) -> Vec<Vec<String>> {
    if class.kind() != "class_declaration" {
        return Vec::new();
    }
    annotation_names(class, source)
        .iter()
        .filter_map(|name| match simple_annotation_name(name) {
            "RequiredArgsConstructor" => Some(collaborators(class, source, is_required)),
            "AllArgsConstructor" => Some(collaborators(class, source, is_assignable)),
            _ => None,
        })
        .filter(|collaborators| !collaborators.is_empty())
        .collect()
}

type FieldFilter = fn(field: Node<'_>, has_value: bool, source: &str) -> bool;

fn collaborators(class: Node<'_>, source: &str, is_parameter: FieldFilter) -> Vec<String> {
    let members = class.child_by_field_name("body").map(named_children);
    members
        .unwrap_or_default()
        .into_iter()
        .filter(|member| member.kind() == "field_declaration")
        .filter(|field| !has_modifier(*field, source, "static") && !is_injected(*field, source))
        .flat_map(|field| field_collaborators(field, source, is_parameter))
        .collect()
}

fn field_collaborators(field: Node<'_>, source: &str, is_parameter: FieldFilter) -> Vec<String> {
    let ty = field.child_by_field_name("type");
    let Some(name) = ty.and_then(|ty| collaborator_type(ty, source)) else {
        return Vec::new();
    };
    named_children(field)
        .into_iter()
        .filter(|child| child.kind() == "variable_declarator")
        .filter(|item| is_parameter(field, item.child_by_field_name("value").is_some(), source))
        .map(|_| name.clone())
        .collect()
}

/// `final` and `@NonNull` fields need a value.
fn is_required(field: Node<'_>, has_value: bool, source: &str) -> bool {
    let is_non_null = |name: &String| simple_annotation_name(name) == "NonNull";
    !has_value
        && (has_modifier(field, source, "final")
            || annotation_names(field, source).iter().any(is_non_null))
}

/// A `final` field with a value cannot be set again.
fn is_assignable(field: Node<'_>, has_value: bool, source: &str) -> bool {
    !(has_value && has_modifier(field, source, "final"))
}

//! Types as Java code writes them.

use crate::syntax::{children, named_children};
use extract_common::node_text;
use tree_sitter::Node;

/// `Map.Entry[]` of `Map.Entry<K, V>[]`: the name without type arguments and annotations.
pub(super) fn written_type(node: Node<'_>, source: &str) -> String {
    match node.kind() {
        "generic_type" => first_type(node, source),
        "annotated_type" => {
            let last = named_children(node).pop();
            last.map(|it| written_type(it, source)).unwrap_or_default()
        }
        "array_type" => {
            let element = node.child_by_field_name("element");
            let element = element.map(|it| written_type(it, source));
            let dimensions = node.child_by_field_name("dimensions");
            let dimensions = dimensions.map_or(1, |it| node_text(it, source).matches('[').count());
            element.unwrap_or_default() + &"[]".repeat(dimensions)
        }
        "scoped_type_identifier" => {
            let parts = named_children(node).into_iter();
            let parts = parts.filter(|it| !it.kind().ends_with("annotation"));
            let parts: Vec<String> = parts.map(|it| written_type(it, source)).collect();
            parts.join(".")
        }
        _ => node_text(node, source).split_whitespace().collect(),
    }
}

fn first_type(node: Node<'_>, source: &str) -> String {
    let first = named_children(node).into_iter().next();
    first.map(|it| written_type(it, source)).unwrap_or_default()
}

/// The names in `<T extends Shop, U>` of a class or method.
pub(super) fn type_parameters(node: Node<'_>, source: &str) -> Vec<String> {
    let lists = children(node)
        .into_iter()
        .filter(|it| it.kind() == "type_parameters");
    let parameters = lists.flat_map(named_children);
    let name = |parameter| {
        let mut parts = named_children(parameter).into_iter();
        parts.find(|part| matches!(part.kind(), "type_identifier" | "identifier"))
    };
    let names = parameters.filter_map(name);
    names
        .map(|name| node_text(name, source).to_string())
        .collect()
}

/// A parameter of a method, constructor, or lambda, with the type that it is written with.
pub(super) struct Parameter {
    pub(super) name: String,
    pub(super) ty: String,
    pub(super) is_variadic: bool,
}

pub(super) fn parameters(list: Node<'_>, source: &str) -> Vec<Parameter> {
    named_children(list)
        .into_iter()
        .filter_map(|node| parameter(node, source))
        .collect()
}

fn parameter(node: Node<'_>, source: &str) -> Option<Parameter> {
    let text = |node| node_text(node, source).to_string();
    match node.kind() {
        "formal_parameter" => Some(Parameter {
            name: text(node.child_by_field_name("name")?),
            ty: with_dimensions(node.child_by_field_name("type")?, node, source),
            is_variadic: false,
        }),
        "spread_parameter" => {
            let parts = named_children(node);
            let is_type =
                |it: &&Node<'_>| !matches!(it.kind(), "modifiers" | "variable_declarator");
            let variable = parts.iter().find(|it| it.kind() == "variable_declarator")?;
            Some(Parameter {
                name: text(variable.child_by_field_name("name")?),
                ty: written_type(*parts.iter().find(is_type)?, source) + "[]",
                is_variadic: true,
            })
        }
        _ => None,
    }
}

/// The type of `int a[]`, where `declarator` has the brackets.
pub(super) fn with_dimensions(ty: Node<'_>, declarator: Node<'_>, source: &str) -> String {
    let dimensions = declarator.child_by_field_name("dimensions");
    let count = dimensions.map_or(0, |it| node_text(it, source).matches('[').count());
    written_type(ty, source) + &"[]".repeat(count)
}

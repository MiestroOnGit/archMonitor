//! The variables and fields that JavaScript and TypeScript code declares.

use super::{function_value, name_of, named_children};
use crate::ts::node_text;
use crate::usage::{bound_in, Place, Variable};

/// `is_typed` says whether a variable keeps the type of its first value.
pub(super) fn variables<'t>(place: &Place<'t, '_>, is_typed: bool) -> Vec<Variable<'t>> {
    let node = place.node;
    let field = |name| node.child_by_field_name(name);
    match node.kind() {
        "variable_declarator" => {
            let is_fixed = is_typed
                || place
                    .parent()
                    .is_some_and(|it| node_text(it, place.source).starts_with("const"));
            match field("name") {
                // The function is known by its name.
                Some(name) if name.kind() == "identifier" && function_value(node).is_some() => {
                    Vec::new()
                }
                Some(name) if name.kind() == "identifier" => {
                    let value = field("value").filter(|_| is_fixed);
                    vec![Variable::of(name, field("type"), value)]
                }
                pattern => pattern.map(bound_in).unwrap_or_default(),
            }
        }
        "required_parameter" | "optional_parameter" => {
            let Some(pattern) = field("pattern").filter(|it| it.kind() == "identifier") else {
                return field("pattern").map(bound_in).unwrap_or_default();
            };
            let parameter = Variable::of(pattern, field("type"), field("value"));
            // `constructor(private shop: Shop)`
            let mut parts = named_children(node).into_iter();
            let is_field = parts.any(|it| {
                it.kind() == "accessibility_modifier" || it.kind() == "override_modifier"
            }) || node_text(node, place.source).starts_with("readonly ");
            let of_type = is_field.then(|| parameter.field(true));
            [parameter].into_iter().chain(of_type).collect()
        }
        "formal_parameters" => {
            let parameters = named_children(node).into_iter();
            let untyped = parameters.filter(|it| !it.kind().ends_with("_parameter"));
            untyped.flat_map(bound_in).collect()
        }
        "arrow_function" | "catch_clause" => field("parameter").map(bound_in).unwrap_or_default(),
        "for_in_statement" => field("left").map(bound_in).unwrap_or_default(),
        "field_definition" | "public_field_definition" if function_value(node).is_none() => {
            let name = name_of(node).into_iter();
            name.map(|name| Variable::of(name, field("type"), field("value")).field(true))
                .collect()
        }
        "assignment_expression" if !is_typed => {
            let left = field("left").filter(|it| it.kind() == "member_expression");
            let on_this = left.filter(|it| {
                let object = it.child_by_field_name("object");
                object.is_some_and(|object| object.kind() == "this")
            });
            let name = on_this.and_then(|it| it.child_by_field_name("property"));
            name.map(|name| Variable::of(name, None, field("right")).field(true))
                .into_iter()
                .collect()
        }
        _ => Vec::new(),
    }
}

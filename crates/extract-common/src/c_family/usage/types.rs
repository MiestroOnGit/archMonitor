//! The types and variables of C and C++.

use super::functions::{function_declarator, is_behind_macro};
use super::{child_of_kind, inner_declarator};
use crate::ts::node_text;
use crate::usage::{bound_in, last_named, Place, TypeDeclaration, Variable, Written};
use tree_sitter::Node;

pub(super) fn types(place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
    let node = place.node;
    let name = node.child_by_field_name("name");
    let alias = |name: Node<'_>| TypeDeclaration::alias(node_text(name, place.source));
    match node.kind() {
        "class_specifier" | "struct_specifier" | "union_specifier" => {
            let body = node.child_by_field_name("body");
            let name = name.and_then(|name| written(name, place.source).name());
            let (Some(name), Some(body)) = (name, body) else {
                return Vec::new();
            };
            let mut types = vec![TypeDeclaration::class(&name, bases(node, place.source))];
            if passes_calls_on(body, place.source) {
                types.push(TypeDeclaration::alias(&name));
            }
            types
        }
        "alias_declaration" | "namespace_alias_definition" | "preproc_def" => {
            name.map(alias).into_iter().collect()
        }
        "type_definition" => {
            let mut cursor = node.walk();
            let names = node.children_by_field_name("declarator", &mut cursor);
            // `typedef struct Cart { … } Cart;` only repeats the name.
            let ty = node.child_by_field_name("type");
            let ty = ty.and_then(|ty| ty.child_by_field_name("name"));
            let ty = ty.map(|ty| node_text(ty, place.source));
            let names = names.filter_map(declared_name);
            let names = names.filter(|name| ty != Some(node_text(*name, place.source)));
            names.map(alias).collect()
        }
        "optional_type_parameter_declaration"
        | "type_parameter_declaration"
        | "variadic_type_parameter_declaration" => {
            let name = name.or_else(|| last_named(node));
            name.map(alias).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// The types that a class names behind the `:`. An empty name stands for one that the code
/// does not tell.
fn bases(class: Node<'_>, source: &str) -> Vec<String> {
    let Some(clause) = child_of_kind(class, "base_class_clause") else {
        return Vec::new();
    };
    let parts = clause
        .named_children(&mut clause.walk())
        .collect::<Vec<_>>();
    let is_type = |it: &Node<'_>| !matches!(it.kind(), "access_specifier" | "comment" | "virtual");
    let types = parts.into_iter().filter(is_type);
    types
        .map(|ty| written(ty, source).name().unwrap_or_default())
        .collect()
}

/// Whether a value of the class stands for another one, as a pointer class does with its
/// `operator->`.
fn passes_calls_on(body: Node<'_>, source: &str) -> bool {
    let members = body.named_children(&mut body.walk()).collect::<Vec<_>>();
    let mut names = members.into_iter().filter_map(|member| {
        let declarator = function_declarator(member.child_by_field_name("declarator")?)?;
        declarator.child_by_field_name("declarator")
    });
    names.any(|name| name.kind() == "operator_name" && node_text(name, source).contains("->"))
}

pub(super) fn variables<'t>(place: &Place<'t, '_>) -> Vec<Variable<'t>> {
    let node = place.node;
    let ty = node.child_by_field_name("type");
    let ty = ty.filter(|ty| ty.kind() != "placeholder_type_specifier");
    let value = node.child_by_field_name("value");
    match node.kind() {
        "declaration" | "field_declaration" => {
            let is_field = node.kind() == "field_declaration";
            let mut cursor = node.walk();
            let declarators = node.children_by_field_name("declarator", &mut cursor);
            let declarators = declarators.filter(|it| function_declarator(*it).is_none());
            let variables = declarators.flat_map(|declarator| {
                let value = declarator.child_by_field_name("value").or(value);
                declared(declarator, ty, value)
            });
            let variables = variables.filter(|it| !is_behind_macro(place, it.name));
            let in_block = place.nearest(&["compound_statement"]).is_some();
            let is_alias = ty.is_some_and(|ty| ty.kind() == "type_identifier");
            let variables = variables.map(|it| Variable {
                is_field,
                may_be_function: is_alias && it.value.is_none() && !in_block && !is_field,
                ..it
            });
            variables.collect()
        }
        "for_range_loop" => {
            let declarator = node.child_by_field_name("declarator");
            declarator.map_or_else(Vec::new, |it| declared(it, ty, None))
        }
        "optional_parameter_declaration" | "parameter_declaration" if has_body(place) => {
            let declarator = node.child_by_field_name("declarator");
            declarator.map_or_else(Vec::new, |it| declared(it, ty, None))
        }
        "lambda_capture_initializer" => {
            let name = node.child_by_field_name("left");
            let value = node.child_by_field_name("right");
            let name = name.into_iter();
            name.map(|name| Variable::of(name, None, value)).collect()
        }
        _ => Vec::new(),
    }
}

fn declared<'t>(
    declarator: Node<'t>,
    ty: Option<Node<'t>>,
    value: Option<Node<'t>>,
) -> Vec<Variable<'t>> {
    let mut inner = declarator;
    while let Some(next) = inner_declarator(inner) {
        inner = next;
    }
    match inner.kind() {
        "field_identifier" | "identifier" => vec![Variable::of(inner, ty, value)],
        "structured_binding_declarator" => bound_in(inner),
        _ => Vec::new(),
    }
}

/// The name that a `typedef` gives.
fn declared_name(mut declarator: Node<'_>) -> Option<Node<'_>> {
    while let Some(inner) = inner_declarator(declarator) {
        declarator = inner;
    }
    (declarator.kind() == "type_identifier").then_some(declarator)
}

/// Whether the parameter is one of a function with a body, and not of a prototype.
fn has_body(place: &Place<'_, '_>) -> bool {
    const AROUND: &[&str] = &[
        "catch_clause",
        "declaration",
        "field_declaration",
        "function_definition",
        "lambda_expression",
        "type_definition",
        "type_descriptor",
    ];
    let around = place.nearest(AROUND);
    around.is_some_and(|it| {
        matches!(
            it.kind(),
            "catch_clause" | "function_definition" | "lambda_expression"
        )
    })
}

pub(super) fn written(ty: Node<'_>, source: &str) -> Written {
    const THROUGH: &[&str] = &["class_specifier", "struct_specifier", "type_descriptor"];
    match ty.kind() {
        "primitive_type" | "sized_type_specifier" => Written::Outside,
        "class_specifier" | "struct_specifier" => {
            let name = ty.child_by_field_name("name");
            name.map_or(Written::Unknown, |name| {
                Written::read(name, source, THROUGH)
            })
        }
        _ => Written::read(ty, source, THROUGH),
    }
}

pub(super) fn is_block(kind: &str) -> bool {
    matches!(
        kind,
        "catch_clause"
            | "compound_statement"
            | "field_declaration_list"
            | "for_range_loop"
            | "for_statement"
            | "function_definition"
            | "if_statement"
            | "lambda_expression"
            | "switch_statement"
            | "while_statement"
    )
}

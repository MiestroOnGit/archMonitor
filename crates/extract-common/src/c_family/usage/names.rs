//! What the names in C and C++ code stand for.

use super::child_of_kind;
use super::functions::{is_behind_macro, is_in_block};
use crate::ts::node_text;
use crate::usage::{Import, Imported, Naming, Place, Value};
use tree_sitter::Node;

/// Nodes around a name of something that is no function.
const OTHER: &[&str] = &[
    "attribute",
    "break_statement",
    "destructor_name",
    "enumerator",
    "field_designator",
    "field_initializer",
    "goto_statement",
    "labeled_statement",
    "namespace_alias_definition",
    "namespace_definition",
    "preproc_def",
    "preproc_defined",
    "preproc_function_def",
    "preproc_ifdef",
    "preproc_params",
    "structured_binding_declarator",
];

/// Nodes with a declarator in them that name no field for it.
const DECLARATORS: &[&str] = &[
    "attributed_declarator",
    "parenthesized_declarator",
    "reference_declarator",
    "variadic_declarator",
];

pub(super) fn naming<'t>(place: &Place<'t, '_>) -> Naming<'t> {
    let node = whole_name(place);
    let mut around = place.around.iter().rev().skip_while(|it| **it != node);
    let parent = match node == place.node {
        true => place.parent(),
        false => around.nth(1).copied(),
    };
    let Some(parent) = parent else {
        return Naming::Nothing;
    };
    if is_misread_call(place, parent) {
        return Naming::Any;
    }
    let is_field = |name| parent.child_by_field_name(name) == Some(node);
    if node.kind() == "type_identifier" {
        return type_naming(place);
    }
    if matches!(node.kind(), "namespace_identifier" | "statement_identifier")
        || OTHER.contains(&parent.kind())
        || DECLARATORS.contains(&parent.kind())
        || is_declared(parent, node)
    {
        return Naming::Nothing;
    }
    match parent.kind() {
        "field_expression" if is_field("field") => {
            let Some(receiver) = parent.child_by_field_name("argument") else {
                return Naming::Any;
            };
            let is_arrow = |it: Node<'_>| it.kind() == "->";
            match parent.children(&mut parent.walk()).any(is_arrow) {
                true => Naming::Member(receiver),
                false => Naming::Direct(receiver),
            }
        }
        "qualified_identifier" if is_field("name") => {
            if place.nearest(&["using_declaration"]).is_some() {
                return Naming::Mention;
            }
            match parent.child_by_field_name("scope") {
                Some(scope) => Naming::Within(scope),
                None => Naming::Free,
            }
        }
        _ => Naming::Around,
    }
}

/// Whether the grammar takes a call with this name for something else.
fn is_misread_call(place: &Place<'_, '_>, parent: Node<'_>) -> bool {
    let is_local_prototype = parent.kind() == "function_declarator" && is_in_block(place);
    is_local_prototype || is_behind_macro(place, place.node) || is_inner_argument(place)
}

/// The name with its template arguments, as in `total<int>`.
fn whole_name<'t>(place: &Place<'t, '_>) -> Node<'t> {
    let parent = place.parent();
    let template = parent.filter(|it| {
        matches!(it.kind(), "template_function" | "template_method")
            && it.child_by_field_name("name") == Some(place.node)
    });
    template.unwrap_or(place.node)
}

/// Whether this is the name that a declarator declares. One declaration may have several.
fn is_declared(parent: Node<'_>, name: Node<'_>) -> bool {
    let mut cursor = parent.walk();
    let mut declarators = parent.children_by_field_name("declarator", &mut cursor);
    declarators.any(|it| it == name)
}

/// What looks like a type may be a function, as in `std::thread worker(run);` and
/// `List lines(shop::split<int>(text));`, which the grammar reads as prototypes, and in
/// `Signal<total>` or `Mask<total(1)>`.
fn type_naming<'t>(place: &Place<'t, '_>) -> Naming<'t> {
    let mut scope = None;
    let mut name = place.node;
    for around in place.around.iter().rev() {
        let is_name = around.child_by_field_name("name") == Some(name);
        match around.kind() {
            "qualified_identifier" if is_name => {
                scope = scope.or(around.child_by_field_name("scope"));
            }
            "template_type" if is_name => {}
            "parameter_declaration" | "type_descriptor" => {
                return scope.map_or(Naming::Any, Naming::Within);
            }
            _ => break,
        }
        name = *around;
    }
    Naming::Nothing
}

/// Whether this is `text` in `List lines(split(text));`, which the grammar reads as the name
/// of a parameter.
fn is_inner_argument(place: &Place<'_, '_>) -> bool {
    const AROUND: &[&str] = &["compound_statement", "parameter_declaration"];
    let is_argument = |it: Node<'_>| it.kind() == "parameter_declaration";
    place.parent_is(&["parenthesized_declarator"]) && place.nearest(AROUND).is_some_and(is_argument)
}

pub(super) fn arguments(place: &Place<'_, '_>) -> Option<usize> {
    let mut callee = place.node;
    for around in place.around.iter().rev() {
        let is_part = match around.kind() {
            "call_expression" => {
                let is_called = around.child_by_field_name("function") == Some(callee);
                let arguments = around.child_by_field_name("arguments")?;
                // `total(tax MORE)`, where only the macro knows.
                if arguments.has_error() {
                    return None;
                }
                let mut cursor = arguments.walk();
                let arguments = arguments.named_children(&mut cursor);
                let count = arguments.filter(|it| it.kind() != "comment").count();
                return is_called.then_some(count);
            }
            "field_expression" => around.child_by_field_name("field") == Some(callee),
            "qualified_identifier" | "template_function" | "template_method" => {
                around.child_by_field_name("name") == Some(callee)
            }
            _ => false,
        };
        if !is_part {
            return None;
        }
        callee = *around;
    }
    None
}

pub(super) fn value<'t>(expression: Node<'t>, source: &str) -> Value<'t> {
    let field = |name| expression.child_by_field_name(name);
    let found = match expression.kind() {
        "this" => Some(Value::This),
        "identifier" => Some(Value::Name(expression)),
        "namespace_identifier" | "template_type" => Some(Value::Of(expression)),
        "field_expression" => match (field("argument"), field("field")) {
            (Some(receiver), Some(name)) => Some(Value::Member(receiver, name)),
            _ => None,
        },
        "qualified_identifier" => match (field("scope"), field("name")) {
            (Some(scope), Some(name)) => Some(match name.kind() {
                "identifier" => Value::Member(scope, name),
                _ => Value::Same(name),
            }),
            (None, Some(name)) => Some(Value::Same(name)),
            _ => None,
        },
        "call_expression" => field("function")
            .map(|callee| cast_type(callee, source).map_or(Value::Call(callee), Value::Of)),
        "cast_expression" | "compound_literal_expression" | "new_expression" => {
            field("type").map(Value::Of)
        }
        "parenthesized_expression" => expression.named_child(0).map(Value::Same),
        "pointer_expression" => field("argument").map(Value::Same),
        "char_literal" | "false" | "number_literal" | "raw_string_literal" | "string_literal"
        | "true" => Some(Value::Outside),
        _ => None,
    };
    found.unwrap_or(Value::Unknown)
}

/// `Shop *` of `static_cast<Shop *>`.
fn cast_type<'t>(callee: Node<'t>, source: &str) -> Option<Node<'t>> {
    if callee.kind() != "template_function" {
        return None;
    }
    let name = node_text(callee.child_by_field_name("name")?, source);
    let is_cast = name.ends_with("_cast");
    let arguments = callee.child_by_field_name("arguments");
    let ty = arguments.and_then(|it| child_of_kind(it, "type_descriptor"));
    ty.filter(|_| is_cast)
}

/// What `using` and an alias of a namespace give a name.
pub(super) fn imports(place: &Place<'_, '_>) -> Vec<Import> {
    let node = place.node;
    let children = || node.children(&mut node.walk()).collect::<Vec<_>>();
    let import = match node.kind() {
        "using_declaration" => {
            let path = node.named_child(0);
            let mut path = path.map_or_else(Vec::new, |path| parts(path, place.source));
            if children().iter().any(|it| it.kind() == "namespace") {
                Some(Import::everything(path))
            } else {
                let item = path.pop();
                item.map(|item| Import::new(item.clone(), path, Imported::Item(item)))
            }
        }
        "namespace_alias_definition" => {
            let name = node.child_by_field_name("name");
            let path = node.named_child(1);
            name.zip(path).map(|(name, path)| {
                let name = node_text(name, place.source);
                Import::new(name, parts(path, place.source), Imported::Module)
            })
        }
        _ => None,
    };
    import.into_iter().collect()
}

/// The names of `a::b::c`.
fn parts(path: Node<'_>, source: &str) -> Vec<String> {
    let parts = node_text(path, source).split("::").map(str::trim);
    let parts = parts.filter(|part| !part.is_empty());
    parts.map(str::to_string).collect()
}

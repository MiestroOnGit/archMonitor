//! The functions that JavaScript and TypeScript code declares.

use super::{function_value, name_of, named_children};
use crate::ts::node_text;
use crate::usage::{Named, Place};
use tree_sitter::Node;

/// Methods that the language itself calls.
const LANGUAGE_METHODS: &[&str] = &[
    "catch", "finally", "inspect", "next", "return", "then", "throw", "toJSON", "toString",
    "valueOf",
];

/// Exports that a framework finds by their name.
const FRAMEWORK_EXPORTS: &[&str] = &[
    "DELETE",
    "GET",
    "HEAD",
    "OPTIONS",
    "PATCH",
    "POST",
    "PUT",
    "action",
    "activate",
    "clientAction",
    "clientLoader",
    "deactivate",
    "down",
    "generateImageMetadata",
    "generateMetadata",
    "generateStaticParams",
    "getInitialProps",
    "getServerSideProps",
    "getStaticPaths",
    "getStaticProps",
    "handler",
    "handle",
    "handleError",
    "handleFetch",
    "headers",
    "init",
    "links",
    "load",
    "loader",
    "meta",
    "middleware",
    "proxy",
    "register",
    "reroute",
    "shouldRevalidate",
    "up",
];

/// Decorators of classes whose methods only code calls.
const PLAIN_DECORATORS: &[&str] = &["Injectable", "sealed"];

/// The function that this node declares.
pub(super) fn function<'t>(place: &Place<'t, '_>) -> Option<Named<'t>> {
    let node = place.node;
    let name = name_of(node)?;
    let text = node_text(name, place.source);
    let function = Named {
        returns: node.child_by_field_name("return_type"),
        ..Named::new(name)
    };
    match node.kind() {
        "function_declaration" | "generator_function_declaration" => Some(Named {
            is_entry_point: is_for_framework(place, text),
            ..function
        }),
        "variable_declarator" => {
            let value = function_value(node)?;
            let is_name = name.kind() == "identifier";
            is_name.then_some(Named {
                returns: value.child_by_field_name("return_type"),
                is_entry_point: is_for_framework(place, text),
                ..function
            })
        }
        "abstract_method_signature" | "function_signature" | "method_signature" => Some(Named {
            is_prototype: true,
            ..function
        }),
        "field_definition" | "method_definition" | "public_field_definition" => {
            if node.kind() != "method_definition" {
                function_value(node)?;
            }
            let is_method = place.parent_is(&["class_body"]) && text != "constructor";
            let is_name = name.kind().ends_with("identifier");
            (is_method && is_name).then_some(Named {
                is_entry_point: LANGUAGE_METHODS.contains(&text)
                    || is_decorated(node)
                    || has_decorated_class(place),
                ..function
            })
        }
        _ => None,
    }
}

/// Whether an export has a name that a framework looks for, or none that code would use.
fn is_for_framework(place: &Place<'_, '_>, name: &str) -> bool {
    let is_variable = place.node.kind() == "variable_declarator";
    let export = if is_variable {
        place.above(1)
    } else {
        place.parent()
    };
    let export = export.filter(|it| it.kind() == "export_statement");
    export.is_some_and(|export| {
        let mut parts = export
            .children(&mut export.walk())
            .collect::<Vec<_>>()
            .into_iter();
        let is_default = parts.any(|it| it.kind() == "default");
        is_default || FRAMEWORK_EXPORTS.contains(&name)
    })
}

/// Whether a member of a class has a decorator, inside it or in front of it.
fn is_decorated(member: Node<'_>) -> bool {
    let is_decorator = |node: &Node<'_>| node.kind() == "decorator";
    let before = member.prev_named_sibling();
    before.as_ref().is_some_and(is_decorator) || named_children(member).iter().any(is_decorator)
}

/// Whether a decorator may have something other than code call the methods of the class,
/// such as a template.
fn has_decorated_class(place: &Place<'_, '_>) -> bool {
    let class = place.above(1);
    let around = place.above(2).filter(|it| it.kind() == "export_statement");
    let parts = class.into_iter().chain(around).flat_map(named_children);
    let mut decorators = parts.filter(|it| it.kind() == "decorator");
    decorators.any(|decorator| {
        let text = node_text(decorator, place.source).trim_start_matches('@');
        let name = text.split('(').next().unwrap_or(text);
        !PLAIN_DECORATORS.contains(&name)
    })
}

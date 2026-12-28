//! Functions and their uses in Rust.

use super::macros::macros_as_calls;
use super::modules::{self, imports};
use crate::paths::{gated_children, named_children};
use archmonitor_plugin_api::{LanguageId, SourceFile};
use extract_common::usage::{
    bound_in, last_named, parse_as_is, Import, Named, Naming, Overrides, Place, Traits,
    TypeDeclaration, UsageSyntax, Value, Variable, Written,
};
use extract_common::{node_text, parse_source, Node, Tree};
use std::borrow::Cow;

/// Attributes that let nothing else call a function.
const PLAIN_ATTRIBUTES: &[&str] = &[
    "allow",
    "async_trait",
    "automock",
    "cfg",
    "cfg_attr",
    "cold",
    "deny",
    "deprecated",
    "derive",
    "doc",
    "expect",
    "forbid",
    "inline",
    "instrument",
    "must_use",
    "rustfmt::skip",
    "target_feature",
    "track_caller",
    "warn",
];

/// The types that stand for the one inside them.
const THROUGH: &[&str] = &[
    "abstract_type",
    "dynamic_type",
    "pointer_type",
    "reference_type",
];

pub(crate) struct RustUsage;

impl UsageSyntax for RustUsage {
    fn language(&self) -> LanguageId {
        LanguageId::rust()
    }

    fn traits(&self) -> Traits {
        Traits {
            separator: "::",
            has_wrappers: true,
            modules: modules::RULES,
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        let calls = macros_as_calls(&file.contents).and_then(|source| {
            let tree = parse_source(tree_sitter_rust::LANGUAGE.into(), &source).ok()?;
            let is_readable = !tree.root_node().has_error();
            is_readable.then_some((Cow::Owned(source), tree))
        });
        calls.or_else(|| parse_as_is(tree_sitter_rust::LANGUAGE.into(), file))
    }

    fn module(&self, file: &SourceFile, _root: Node<'_>) -> Vec<String> {
        modules::module(file)
    }

    fn imports(&self, place: &Place<'_, '_>) -> Vec<Import> {
        match place.node.kind() {
            "use_declaration" => imports(place.node, place.source),
            _ => Vec::new(),
        }
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        if !matches!(
            place.node.kind(),
            "function_item" | "function_signature_item"
        ) {
            return None;
        }
        let name = place.node.child_by_field_name("name")?;
        let around = place
            .above(1)
            .filter(|_| place.parent_is(&["declaration_list"]));
        let function = Named {
            returns: place.node.child_by_field_name("return_type"),
            is_entry_point: has_attribute(place.node, place.source),
            overrides: Overrides::No,
            ..Named::new(name)
        };
        Some(match around.map(|it| it.kind()) {
            Some("trait_item") => Named {
                is_extension: true,
                ..function
            },
            Some("foreign_mod_item") => Named {
                is_prototype: true,
                ..function
            },
            Some("impl_item") => in_impl(around?, function, place.source),
            _ => Named {
                is_entry_point: function.is_entry_point || node_text(name, place.source) == "main",
                ..function
            },
        })
    }

    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        let node = place.node;
        let text = |field| {
            let name = node.child_by_field_name(field)?;
            Some(node_text(name, place.source))
        };
        let short = |ty| self.written(ty, place.source).name();
        let found = match node.kind() {
            "struct_item" | "enum_item" | "union_item" => {
                text("name").map(|name| TypeDeclaration::class(name, Vec::new()))
            }
            "trait_item" => {
                let bounds = node.child_by_field_name("bounds");
                let bounds = bounds.map(named_children).unwrap_or_default();
                let bounds = bounds.into_iter().filter_map(short).collect();
                text("name").map(|name| TypeDeclaration::class(name, bounds))
            }
            "impl_item" => {
                let contract = node.child_by_field_name("trait").and_then(short);
                let ty = node.child_by_field_name("type").and_then(short);
                ty.map(|name| TypeDeclaration::class(&name, contract.into_iter().collect()))
            }
            "type_item" | "associated_type" | "type_parameter" => {
                text("name").map(TypeDeclaration::alias)
            }
            "use_as_clause" => text("alias").map(TypeDeclaration::alias),
            _ => None,
        };
        found.into_iter().collect()
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        let node = place.node;
        let field = |name| node.child_by_field_name(name);
        match node.kind() {
            "let_declaration" | "parameter" => match field("pattern") {
                Some(name) if name.kind() == "identifier" => {
                    vec![Variable::of(name, field("type"), field("value"))]
                }
                pattern => pattern.map(bound_in).unwrap_or_default(),
            },
            "for_expression" | "let_condition" => {
                field("pattern").map(bound_in).unwrap_or_default()
            }
            // The condition of an arm is a part of its pattern.
            "match_pattern" => node.named_child(0).map(bound_in).unwrap_or_default(),
            "closure_parameters" => {
                let parameters = named_children(node).into_iter();
                let untyped = parameters.filter(|it| it.kind() != "parameter");
                untyped.flat_map(bound_in).collect()
            }
            "field_declaration" | "const_item" | "static_item" => {
                let is_field = node.kind() == "field_declaration"
                    || place.above(1).is_some_and(|it| it.kind() == "impl_item");
                let name = field("name").into_iter();
                name.map(|name| Variable::of(name, field("type"), None).field(is_field))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        let Some(parent) = place.parent() else {
            return Naming::Nothing;
        };
        if place.node.kind() == "type_identifier" {
            return Naming::Nothing;
        }
        if place.nearest(&["token_tree"]).is_some() {
            return Naming::Any;
        }
        if is_macro(place) {
            return Naming::Nothing;
        }
        if place.nearest(&["use_declaration"]).is_some() {
            // Code that uses the function has its name, unless the import gives another one.
            let renamed = place.nearest(&["use_as_clause"]);
            let is_renamed = renamed.is_some_and(|it| {
                let path = it.child_by_field_name("path");
                path.is_some_and(|path| path.end_byte() == place.node.end_byte())
            });
            return if is_renamed {
                Naming::Renamed
            } else {
                Naming::Mention
            };
        }
        match parent.kind() {
            "field_expression" => {
                let is_called = place.above(1).is_some_and(|it| {
                    it.kind() == "generic_function"
                        || it.child_by_field_name("function") == Some(parent)
                });
                let receiver = parent.child_by_field_name("value");
                match receiver.filter(|_| is_called && place.is_field("field")) {
                    Some(receiver) => Naming::Member(receiver),
                    None if place.is_field("value") => Naming::Free,
                    None => Naming::Nothing,
                }
            }
            "scoped_identifier" if place.is_field("name") => {
                let path = parent.child_by_field_name("path");
                path.map_or(Naming::Any, |path| in_path(path, place.source))
            }
            "attribute"
            | "enum_variant"
            | "field_pattern"
            | "label"
            | "lifetime"
            | "macro_definition"
            | "mod_item"
            | "scoped_identifier"
            | "scoped_type_identifier" => Naming::Nothing,
            "macro_invocation" if place.is_field("macro") => Naming::Nothing,
            // `println!("{sum}", sum = 1)`
            "assignment_expression" if place.is_field("left") && is_argument(place) => {
                Naming::Nothing
            }
            _ if place.node.kind() == "field_identifier" => Naming::Nothing,
            _ => Naming::Free,
        }
    }

    fn value<'t>(&self, expression: Node<'t>, source: &str) -> Value<'t> {
        let field = |name| expression.child_by_field_name(name);
        let found = match expression.kind() {
            "self" => Some(Value::This),
            "identifier" | "type_identifier" => Some(match node_text(expression, source) {
                "Self" => Value::This,
                _ => Value::Name(expression),
            }),
            "scoped_identifier" | "scoped_type_identifier" => field("path")
                .zip(field("name"))
                .map(|(path, name)| Value::Member(path, name)),
            "field_expression" => field("value")
                .zip(field("field"))
                .map(|(value, name)| Value::Member(value, name)),
            "call_expression" => field("function").map(Value::Call),
            "generic_function" => field("function").map(Value::Same),
            "reference_expression" => field("value").map(Value::Same),
            "await_expression" | "parenthesized_expression" | "unary_expression" => {
                expression.named_child(0).map(Value::Same)
            }
            "generic_type" => Some(Value::Of(expression)),
            "type_cast_expression" => field("type").map(Value::Of),
            "struct_expression" => field("name").map(Value::Of),
            kind if kind.ends_with("_literal") => Some(Value::Outside),
            _ => None,
        };
        found.unwrap_or(Value::Unknown)
    }

    fn written(&self, ty: Node<'_>, source: &str) -> Written {
        if ty.kind() == "primitive_type" {
            return Written::Outside;
        }
        // `T::Item` is what another type says.
        let path = ty.child_by_field_name("path");
        let is_associated = path.is_some_and(|path| {
            let last = last_named(path).unwrap_or(path);
            node_text(last, source).starts_with(char::is_uppercase)
        });
        match Written::read(ty, source, THROUGH) {
            _ if is_associated => Written::Unknown,
            Written::Named { name, .. } if name == "Self" => Written::Own,
            Written::Named { inner, .. } if inner.iter().any(|name| name == "Self") => {
                Written::Unknown
            }
            written => written,
        }
    }

    fn is_block(&self, kind: &str) -> bool {
        matches!(
            kind,
            "block"
                | "closure_expression"
                | "for_expression"
                | "function_item"
                | "if_expression"
                | "match_arm"
                | "mod_item"
                | "while_expression"
        )
    }

    fn children<'t>(&self, node: Node<'t>, source: &str) -> Vec<(Node<'t>, bool)> {
        gated_children(node, source)
    }
}

/// Whether it is the name of a macro that became a call for the grammar.
fn is_macro(place: &Place<'_, '_>) -> bool {
    let after = |source: &str| source.as_bytes().get(place.node.end_byte()).copied();
    after(&place.file.contents) == Some(b'!') && after(place.source) == Some(b' ')
}

/// Whether the expression around the name is an argument of a call.
fn is_argument(place: &Place<'_, '_>) -> bool {
    place.above(1).is_some_and(|it| it.kind() == "arguments")
}

/// The function with what the `impl` around it says.
fn in_impl<'t>(implementation: Node<'_>, function: Named<'t>, source: &str) -> Named<'t> {
    let contract = implementation.child_by_field_name("trait");
    let contract = contract.and_then(|it| Written::read(it, source, THROUGH).name());
    let is_exported = has_attribute(implementation, source);
    Named {
        is_entry_point: function.is_entry_point || is_exported,
        is_extension: contract.is_some(),
        overrides: contract.map_or(Overrides::No, Overrides::In),
        ..function
    }
}

/// Whether an attribute may have code made that calls the item, as `#[test]` has.
fn has_attribute(item: Node<'_>, source: &str) -> bool {
    let before = std::iter::successors(item.prev_sibling(), |it| it.prev_sibling());
    let mut attributes = before
        .take_while(|it| it.kind() == "attribute_item" || it.kind().ends_with("comment"))
        .filter_map(|it| it.named_child(0).filter(|it| it.kind() == "attribute"));
    attributes.any(|attribute| {
        let name = attribute.named_child(0);
        let name = name.map_or("", |name| node_text(name, source));
        let short = name.rsplit("::").next().unwrap_or(name);
        !(PLAIN_ATTRIBUTES.contains(&name)
            || PLAIN_ATTRIBUTES.contains(&short)
            || name.starts_with("clippy::"))
    })
}

/// Where the name behind this path is.
fn in_path<'t>(path: Node<'t>, source: &str) -> Naming<'t> {
    // `shop::total` and `crate::shop::total`, but not `Shop::total`.
    let last = path.child_by_field_name("name").unwrap_or(path);
    let is_module = matches!(last.kind(), "crate" | "identifier" | "self" | "super")
        && node_text(last, source).starts_with(char::is_lowercase);
    match is_module {
        true => Naming::InModule(path),
        false => Naming::Member(path),
    }
}

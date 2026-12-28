//! Functions and their uses in Kotlin.

mod modules;

use crate::newer_syntax::readable_text;
use crate::syntax::{annotation_names, child_of_kind, has_modifier, named_children};
use archmonitor_plugin_api::{LanguageId, SourceFile};
use extract_common::usage::{
    Import, Named, Naming, OutsideTypes, Overrides, Place, Traits, TypeDeclaration, UsageSyntax,
    Value, Variable, Written,
};
use extract_common::{node_text, parse_source, Node, Tree};
use std::borrow::Cow;

/// Annotations that let nothing else call a function. One for an experimental interface
/// ends with `Api`.
const PLAIN_ANNOTATIONS: &[&str] = &[
    "AnyThread",
    "CheckResult",
    "Composable",
    "Contract",
    "Deprecated",
    "JvmName",
    "JvmOverloads",
    "JvmStatic",
    "JvmSynthetic",
    "MainThread",
    "NonNull",
    "Nullable",
    "OptIn",
    "ReadOnlyComposable",
    "RequiresApi",
    "RestrictTo",
    "Stable",
    "Suppress",
    "SuppressLint",
    "SuppressWarnings",
    "Synchronized",
    "Throws",
    "UiThread",
    "VisibleForTesting",
    "WorkerThread",
];

/// Types of the library that no type of a project extends.
const FINAL_TYPES: &[&str] = &[
    "Array",
    "Boolean",
    "Byte",
    "ByteArray",
    "Char",
    "CharArray",
    "Double",
    "File",
    "Float",
    "Int",
    "IntArray",
    "Long",
    "LongArray",
    "Path",
    "Regex",
    "Short",
    "String",
    "StringBuilder",
    "UByte",
    "UInt",
    "ULong",
    "URI",
    "URL",
    "UUID",
    "Unit",
];

pub(crate) struct KotlinUsage;

impl UsageSyntax for KotlinUsage {
    fn language(&self) -> LanguageId {
        LanguageId::kotlin()
    }

    fn traits(&self) -> Traits {
        Traits {
            // `if (it is Cart)` gives a value of another type the methods of a cart.
            outside: OutsideTypes::These(FINAL_TYPES),
            has_plain_fields: true,
            calls_past_variables: true,
            rebinds_this: &["anonymous_function", "lambda_literal", "object_literal"],
            peers: &["java"],
            modules: modules::RULES,
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        let source = readable_text(&file.contents);
        let tree = parse_source(tree_sitter_kotlin_ng::LANGUAGE.into(), &source).ok()?;
        Some((Cow::Owned(source), tree))
    }

    fn module(&self, file: &SourceFile, root: Node<'_>) -> Vec<String> {
        modules::module(file, root)
    }

    fn imports(&self, place: &Place<'_, '_>) -> Vec<Import> {
        let import = modules::import_of(place);
        import.into_iter().collect()
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        let node = place.node;
        if node.kind() != "function_declaration" {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        let has = |modifier| has_modifier(node, modifier, place.source);
        let annotations = annotation_names(node, place.source);
        let is_plain = |name: &String| {
            let name = name.rsplit('.').next().unwrap_or(name);
            PLAIN_ANNOTATIONS.contains(&name) || name.ends_with("Api")
        };
        let list = child_of_kind(node, "function_value_parameters");
        let parameters = list.map(|list| Parameters::read(list, place.source));
        let receiver = name.prev_named_sibling();
        Some(Named {
            arguments: parameters.as_ref().map(|it| it.count),
            parameters: parameters.map(|it| it.types),
            returns: list.and_then(|list| {
                let after = list.next_named_sibling();
                after.filter(|it| it.kind().ends_with("_type"))
            }),
            is_entry_point: has("operator")
                || !annotations.iter().all(is_plain)
                || node_text(name, place.source) == "main",
            is_extension: receiver.is_some_and(|it| it.kind().ends_with("_type")),
            overrides: if has("override") {
                Overrides::Yes
            } else {
                Overrides::No
            },
            ..Named::new(name)
        })
    }

    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        let node = place.node;
        let class = |name: Node<'_>| {
            let supertypes = supertypes(node).into_iter();
            // An empty name stands for one that the code does not tell.
            let supertypes =
                supertypes.map(|ty| self.written(ty, place.source).name().unwrap_or_default());
            TypeDeclaration::class(node_text(name, place.source), supertypes.collect())
        };
        let found = match node.kind() {
            "class_declaration" | "object_declaration" => {
                node.child_by_field_name("name").map(class)
            }
            // Its members are those of the class around it.
            "companion_object" => {
                let outer = place.nearest(&["class_declaration"]);
                outer
                    .and_then(|it| it.child_by_field_name("name"))
                    .map(class)
            }
            "type_alias" | "type_parameter" => child_of_kind(node, "identifier")
                .map(|name| TypeDeclaration::alias(node_text(name, place.source))),
            "import" => child_of_kind(node, "identifier")
                .map(|name| TypeDeclaration::alias(node_text(name, place.source))),
            _ => None,
        };
        found.into_iter().collect()
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        let node = place.node;
        let is_type = |it: &Node<'_>| it.kind().ends_with("_type");
        let ty = || named_children(node).into_iter().find(is_type);
        let name = child_of_kind(node, "identifier");
        let of = |ty, value, is_field| {
            let name = name.into_iter();
            name.map(|name| Variable::of(name, ty, value).field(is_field))
                .collect()
        };
        match node.kind() {
            "variable_declaration" => {
                let parent = place.parent();
                let property = parent.filter(|it| it.kind() == "property_declaration");
                let is_member = |it: Node<'_>| it.kind().ends_with("class_body");
                let is_field = property.is_some() && place.above(1).is_some_and(is_member);
                of(ty(), property.and_then(initial_value), is_field)
            }
            "class_parameter" => of(ty(), None, true),
            "catch_block" | "parameter" => of(ty(), None, false),
            _ => Vec::new(),
        }
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        let Some(parent) = place.parent() else {
            return Naming::Nothing;
        };
        if let Some(import) = place.nearest(&["import"]) {
            let is_renamed = child_of_kind(import, "identifier").is_some();
            return if is_renamed {
                Naming::Renamed
            } else {
                Naming::Mention
            };
        }
        let is_named = |name| parent.child_by_field_name(name) == Some(place.node);
        match parent.kind() {
            // A plain name or `cart.total` is no function.
            _ if !is_named("name") && !self.is_function(place, parent) => Naming::Nothing,
            "navigation_expression" => match parent.named_child(0) {
                Some(receiver) if receiver != place.node => Naming::Member(receiver),
                _ => Naming::Around,
            },
            "infix_expression" => parent.named_child(0).map_or(Naming::Any, Naming::Member),
            "enum_entry"
            | "qualified_identifier"
            | "this_expression"
            | "type_alias"
            | "type_parameter"
            | "user_type" => Naming::Nothing,
            // The name of an argument in `total(count = 1)`.
            "value_argument" if place.node.next_sibling().is_some_and(|it| it.kind() == "=") => {
                Naming::Nothing
            }
            _ if is_named("name") => Naming::Nothing,
            _ => Naming::Around,
        }
    }

    fn arguments(&self, place: &Place<'_, '_>) -> Option<usize> {
        let mut callee = place.node;
        let mut around = place.around.iter().rev().peekable();
        // The grammar reads `!total(1)` as a call of `!total`.
        if let Some(negated) = around.next_if(|it| it.kind() == "unary_expression") {
            callee = *negated;
        }
        if let Some(access) = around.next_if(|it| it.kind() == "navigation_expression") {
            if access.named_child(0) == Some(callee) {
                return None;
            }
            callee = *access;
        }
        let call = around.next_if(|it| it.kind() == "call_expression")?;
        if call.named_child(0) != Some(callee) {
            return None;
        }
        // The lambda behind `run(1) { … }` is in a call around this one.
        let outer = around.next_if(|it| it.kind() == "call_expression");
        let outer = outer.filter(|it| it.named_child(0) == Some(*call));
        let parts = named_children(*call).into_iter();
        let parts = parts.chain(outer.map(|it| named_children(*it)).unwrap_or_default());
        let count = parts.map(|part| match part.kind() {
            "value_arguments" => named_children(part).len(),
            "annotated_lambda" => 1,
            _ => 0,
        });
        Some(count.sum())
    }

    fn value<'t>(&self, expression: Node<'t>, source: &str) -> Value<'t> {
        let first = expression.named_child(0);
        let found = match expression.kind() {
            "this_expression" | "super_expression" if first.is_none() => Some(Value::This),
            "identifier" => Some(match node_text(expression, source) {
                "null" => Value::Unknown,
                _ => Value::Name(expression),
            }),
            "navigation_expression" => first
                .zip(extract_common::usage::last_named(expression))
                .map(|(receiver, name)| Value::Member(receiver, name)),
            "call_expression" => first.map(|callee| match callee.kind() {
                "call_expression" => Value::Same(callee),
                _ => Value::Call(callee),
            }),
            "as_expression" => expression.child_by_field_name("right").map(Value::Of),
            "parenthesized_expression" => first.map(Value::Same),
            // `cart!!`, and `!cart` in what the grammar makes of `!cart.isEmpty()`.
            "unary_expression" => first.map(Value::Same),
            "number_literal" | "string_literal" => Some(Value::Outside),
            _ => None,
        };
        found.unwrap_or(Value::Unknown)
    }

    fn written(&self, ty: Node<'_>, source: &str) -> Written {
        let inner = |ty: Node<'_>| {
            let inner = ty.named_child(0);
            inner.map_or(Written::Unknown, |inner| self.written(inner, source))
        };
        match ty.kind() {
            "nullable_type" | "parenthesized_type" => inner(ty),
            "user_type" => {
                let mut parts = named_children(ty).into_iter();
                let name = parts.rfind(|it| it.kind() == "identifier");
                name.map_or(Written::Unknown, |name| Written::Named {
                    name: node_text(name, source).to_string(),
                    inner: Vec::new(),
                })
            }
            _ => Written::Unknown,
        }
    }

    fn is_block(&self, kind: &str) -> bool {
        matches!(
            kind,
            "anonymous_function"
                | "block"
                | "catch_block"
                | "for_statement"
                | "function_declaration"
                | "getter"
                | "lambda_literal"
                | "secondary_constructor"
                | "setter"
                | "when_expression"
        )
    }
}

impl KotlinUsage {
    /// Whether the name is one of a function by its place: `total()`, `cart::total`, or
    /// `cart total 1`.
    fn is_function(&self, place: &Place<'_, '_>, parent: Node<'_>) -> bool {
        let is_reference = || {
            let before = place.node.prev_sibling();
            before.is_some_and(|it| it.kind() == "::")
        };
        // The grammar reads `cart.total<Int>(1)` as two comparisons.
        let name = match parent.kind() {
            "navigation_expression" => parent,
            _ => place.node,
        };
        let has_types = || name.next_sibling().is_some_and(|it| it.kind() == "<");
        let is_infix =
            || parent.kind() == "infix_expression" && parent.named_child(1) == Some(place.node);
        is_infix() || is_reference() || has_types() || self.arguments(place).is_some()
    }
}

/// The types that a class names behind the `:`.
fn supertypes(class: Node<'_>) -> Vec<Node<'_>> {
    let specifiers = child_of_kind(class, "delegation_specifiers");
    let specifiers = specifiers.map(named_children).unwrap_or_default();
    let types = specifiers.into_iter().filter_map(|specifier| {
        let ty = specifier.named_child(0)?;
        match ty.kind() {
            "constructor_invocation" | "explicit_delegation" => ty.named_child(0),
            _ => Some(ty),
        }
    });
    types.collect()
}

/// `Cart()` of `val cart = Cart()`.
fn initial_value(property: Node<'_>) -> Option<Node<'_>> {
    let parts = property.children(&mut property.walk()).collect::<Vec<_>>();
    let mut after = parts.into_iter().skip_while(|it| it.kind() != "=");
    after.nth(1)
}

struct Parameters {
    types: Vec<String>,
    /// The least and the greatest number of arguments.
    count: (u32, u32),
}

impl Parameters {
    fn read(list: Node<'_>, source: &str) -> Self {
        let parts = list.children(&mut list.walk()).collect::<Vec<_>>();
        let mut types = Vec::new();
        let (mut least, mut has_more) = (0, false);
        for (at, part) in parts.iter().enumerate() {
            if part.kind() == "parameter_modifiers" {
                has_more |= node_text(*part, source).contains("vararg");
            }
            if part.kind() != "parameter" {
                continue;
            }
            let has_default = parts.get(at + 1).is_some_and(|it| it.kind() == "=");
            least += u32::from(!has_default);
            let ty = named_children(*part).into_iter().nth(1);
            types.extend(ty.map(|ty| {
                let words = node_text(ty, source).split_whitespace();
                words.collect::<Vec<_>>().join(" ")
            }));
        }
        let count = match has_more {
            true => (0, u32::MAX),
            false => (least, types.len() as u32),
        };
        Self { types, count }
    }
}

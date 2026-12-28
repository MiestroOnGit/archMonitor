//! Functions and their uses in Go.

mod modules;

use crate::newer_syntax::readable_text;
use archmonitor_plugin_api::{LanguageId, SourceFile};
use extract_common::usage::{
    bound_in, Import, Named, Naming, OutsideTypes, Overrides, Place, Traits, TypeDeclaration,
    UsageSyntax, Value, Variable, Written,
};
use extract_common::{node_text, parse_source, Node, Tree};
use std::borrow::Cow;

/// Methods of interfaces in the standard library, which calls them on any type that has
/// them.
const LIBRARY_METHODS: &[&str] = &[
    "Accept",
    "Addr",
    "As",
    "BlockSize",
    "Close",
    "Deadline",
    "Done",
    "Enabled",
    "Err",
    "Error",
    "Flush",
    "Format",
    "GoString",
    "GobDecode",
    "GobEncode",
    "Handle",
    "Header",
    "Hijack",
    "Info",
    "Is",
    "IsDir",
    "Len",
    "Less",
    "LocalAddr",
    "Lock",
    "LogValue",
    "MarshalBinary",
    "MarshalJSON",
    "MarshalText",
    "MarshalXML",
    "MarshalXMLAttr",
    "MarshalYAML",
    "ModTime",
    "Mode",
    "Open",
    "Pop",
    "Push",
    "Read",
    "ReadAt",
    "ReadByte",
    "ReadDir",
    "ReadFile",
    "ReadFrom",
    "ReadRune",
    "RemoteAddr",
    "RoundTrip",
    "Scan",
    "Seek",
    "ServeHTTP",
    "Set",
    "SetDeadline",
    "SetReadDeadline",
    "SetWriteDeadline",
    "Size",
    "Stat",
    "String",
    "Sum",
    "Swap",
    "Sys",
    "Temporary",
    "Timeout",
    "Unlock",
    "UnmarshalBinary",
    "UnmarshalJSON",
    "UnmarshalText",
    "UnmarshalXML",
    "UnmarshalXMLAttr",
    "UnmarshalYAML",
    "UnreadByte",
    "UnreadRune",
    "Unwrap",
    "Value",
    "WithAttrs",
    "WithGroup",
    "Write",
    "WriteAt",
    "WriteByte",
    "WriteHeader",
    "WriteString",
    "WriteTo",
];

pub(crate) struct GoUsage;

impl UsageSyntax for GoUsage {
    fn language(&self) -> LanguageId {
        LanguageId::go()
    }

    fn traits(&self) -> Traits {
        Traits {
            outside: OutsideTypes::None,
            modules: modules::RULES,
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        let source = readable_text(&file.contents);
        let tree = parse_source(tree_sitter_go::LANGUAGE.into(), &source).ok()?;
        Some((Cow::Owned(source), tree))
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        let node = place.node;
        let name = node.child_by_field_name("name")?;
        let text = node_text(name, place.source);
        let is_entry_point = match node.kind() {
            "function_declaration" => is_called_by_tool(text) || is_exported_to_c(place),
            "method_declaration" => LIBRARY_METHODS.contains(&text),
            _ => return None,
        };
        Some(Named {
            returns: node.child_by_field_name("result").and_then(first_result),
            is_entry_point,
            overrides: Overrides::No,
            ..Named::new(name)
        })
    }

    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        let node = place.node;
        let names = names(node).into_iter();
        let names: Vec<&str> = names.map(|name| node_text(name, place.source)).collect();
        let ty = node.child_by_field_name("type");
        let of = |name: &&str| match (node.kind(), ty) {
            ("type_spec", Some(ty)) => {
                let embedded = embedded(ty).into_iter();
                let embedded = embedded.filter_map(|ty| self.written(ty, place.source).name());
                Some(match ty.kind() {
                    "interface_type" => TypeDeclaration::open(name, embedded.collect()),
                    _ => TypeDeclaration::class(name, embedded.collect()),
                })
            }
            ("type_alias" | "type_parameter_declaration", _) => Some(TypeDeclaration::alias(name)),
            _ => None,
        };
        names.iter().filter_map(of).collect()
    }

    fn module(&self, file: &SourceFile, root: Node<'_>) -> Vec<String> {
        modules::module(file, root)
    }

    fn imports(&self, place: &Place<'_, '_>) -> Vec<Import> {
        let import = modules::import_of(place);
        import.into_iter().collect()
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        let node = place.node;
        let field = |name| node.child_by_field_name(name);
        match node.kind() {
            "parameter_declaration" | "var_spec" | "const_spec" | "field_declaration" => {
                let names = names(node);
                let is_field = node.kind() == "field_declaration";
                if field("type").is_none() {
                    return paired(names, field("value"));
                }
                let names = names.into_iter();
                names
                    .map(|name| Variable::of(name, field("type"), None).field(is_field))
                    .collect()
            }
            "short_var_declaration" => {
                let names = field("left").map(named).unwrap_or_default();
                paired(names, field("right"))
            }
            "variadic_parameter_declaration" => {
                field("name").map(Variable::new).into_iter().collect()
            }
            "range_clause" | "receive_statement" => field("left").map(bound_in).unwrap_or_default(),
            "type_switch_statement" => field("alias").map(bound_in).unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        let parent = place.parent();
        match place.node.kind() {
            "field_identifier" => {
                let selector = parent.filter(|it| it.kind() == "selector_expression");
                let receiver = selector.and_then(|it| it.child_by_field_name("operand"));
                receiver.map_or(Naming::Nothing, Naming::Member)
            }
            // The name of a field in `Cart{Shop: shop}`.
            "identifier"
                if place.above(1).is_some_and(|it| {
                    it.kind() == "keyed_element" && it.child_by_field_name("key") == parent
                }) =>
            {
                Naming::Nothing
            }
            "identifier" => Naming::Free,
            // The grammar takes `total[int](cart)` for a conversion to a type.
            "type_identifier" if place.nearest(&["type_conversion_expression"]).is_some() => {
                Naming::Any
            }
            _ => Naming::Nothing,
        }
    }

    fn value<'t>(&self, expression: Node<'t>, source: &str) -> Value<'t> {
        let field = |name| expression.child_by_field_name(name);
        let found = match expression.kind() {
            "identifier" | "type_identifier" => Some(Value::Name(expression)),
            "selector_expression" => field("operand")
                .zip(field("field"))
                .map(|(operand, name)| Value::Member(operand, name)),
            "call_expression" => field("function").map(|function| {
                let made = field("arguments").and_then(|it| it.named_child(0));
                let is_new = node_text(function, source) == "new";
                match made.filter(|_| is_new) {
                    Some(ty) => Value::Of(ty),
                    None => Value::Call(function),
                }
            }),
            "composite_literal" | "type_assertion_expression" | "type_conversion_expression" => {
                field("type").map(Value::Of)
            }
            "parenthesized_expression" => expression.named_child(0).map(Value::Same),
            // Not the `<-` of a channel.
            "unary_expression" if node_text(expression, source).starts_with(['&', '*']) => {
                field("operand").map(Value::Same)
            }
            _ => None,
        };
        found.unwrap_or(Value::Unknown)
    }

    fn written(&self, ty: Node<'_>, source: &str) -> Written {
        Written::read(ty, source, &["parenthesized_type", "pointer_type"])
    }

    fn is_block(&self, kind: &str) -> bool {
        const BLOCKS: &[&str] = &[
            "block",
            "communication_case",
            "expression_case",
            "expression_switch_statement",
            "for_statement",
            "func_literal",
            "function_declaration",
            "if_statement",
            "method_declaration",
            "type_case",
            "type_switch_statement",
        ];
        BLOCKS.contains(&kind)
    }
}

fn is_called_by_tool(name: &str) -> bool {
    let tests = ["Test", "Benchmark", "Example", "Fuzz"];
    let is_test = |prefix: &str| {
        let rest = name.strip_prefix(prefix);
        rest.is_some_and(|rest| !rest.starts_with(char::is_lowercase))
    };
    matches!(name, "init" | "main") || tests.iter().any(|prefix| is_test(prefix))
}

/// `//export Total` for cgo, and `//go:linkname`.
fn is_exported_to_c(place: &Place<'_, '_>) -> bool {
    let before = std::iter::successors(place.node.prev_sibling(), |it| it.prev_sibling());
    let mut comments = before.take_while(|it| it.kind() == "comment");
    comments.any(|comment| {
        let text = node_text(comment, place.source);
        text.starts_with("//export ") || text.starts_with("//go:linkname ")
    })
}

/// The type of the only result, or of the first one.
fn first_result(result: Node<'_>) -> Option<Node<'_>> {
    if result.kind() != "parameter_list" {
        return Some(result);
    }
    result.named_child(0)?.child_by_field_name("type")
}

/// `a` and `b` of `a, b *Cart`.
fn names(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    let names = node.children_by_field_name("name", &mut cursor);
    names.collect()
}

fn named(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}

/// The types that a type has without a name for them.
fn embedded(ty: Node<'_>) -> Vec<Node<'_>> {
    let members = match ty.kind() {
        "struct_type" => ty.named_child(0).map(named).unwrap_or_default(),
        _ => named(ty),
    };
    let types = members
        .into_iter()
        .filter_map(|member| match member.kind() {
            "field_declaration" if member.child_by_field_name("name").is_none() => {
                member.child_by_field_name("type")
            }
            "type_elem" => member.named_child(0),
            _ => None,
        });
    types.collect()
}

/// The names with their values. Of a call with several results, only the first is known.
fn paired<'t>(names: Vec<Node<'t>>, values: Option<Node<'t>>) -> Vec<Variable<'t>> {
    let values = values.map(named).unwrap_or_default();
    let is_known = |at: usize| at == 0 || values.len() == names.len();
    let names = names.iter().enumerate();
    names
        .map(|(at, name)| {
            let value = values.get(at).filter(|_| is_known(at));
            Variable::of(*name, None, value.copied())
        })
        .collect()
}

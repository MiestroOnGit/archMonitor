//! Functions and their uses in C#.

use crate::syntax::{attribute_names, child_of_kind, has_modifier, named_children, simple_name};
use archmonitor_plugin_api::{LanguageId, SourceFile};
use extract_common::usage::{
    last_named, parse_as_is, Named, Naming, Overrides, Place, Traits, TypeDeclaration, UsageSyntax,
    Value, Variable, Written,
};
use extract_common::{node_text, Node, Tree};
use std::borrow::Cow;

/// Attributes that let nothing else call a method.
const PLAIN_ATTRIBUTES: &[&str] = &[
    "CLSCompliant",
    "CanBeNull",
    "Conditional",
    "DebuggerHidden",
    "DebuggerNonUserCode",
    "DebuggerStepThrough",
    "EditorBrowsable",
    "ExcludeFromCodeCoverage",
    "GeneratedCode",
    "ItemCanBeNull",
    "ItemNotNull",
    "MemberNotNull",
    "MemberNotNullWhen",
    "MethodImpl",
    "MustUseReturnValue",
    "NotNull",
    "Obsolete",
    "Pure",
    "RequiresUnreferencedCode",
    "SecurityCritical",
    "SecuritySafeCritical",
    "SuppressMessage",
    "SupportedOSPlatform",
    "UnconditionalSuppressMessage",
];

/// Methods that the language or a host calls by their names.
const CALLED_BY_NAME: &[&str] = &[
    "Configure",
    "ConfigureServices",
    "Deconstruct",
    "Dispose",
    "DisposeAsync",
    "GetAsyncEnumerator",
    "GetAwaiter",
    "GetEnumerator",
    "GetPinnableReference",
    "Main",
];

pub(crate) struct CSharpUsage;

impl UsageSyntax for CSharpUsage {
    fn language(&self) -> LanguageId {
        LanguageId::csharp()
    }

    fn traits(&self) -> Traits {
        Traits {
            has_plain_fields: true,
            // `using static`
            has_silent_imports: true,
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        parse_as_is(tree_sitter_c_sharp::LANGUAGE.into(), file)
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        let node = place.node;
        let name = node.child_by_field_name("name")?;
        let list = node.child_by_field_name("parameters")?;
        let returns = match node.kind() {
            "method_declaration" => node.child_by_field_name("returns"),
            "local_function_statement" => node.child_by_field_name("type"),
            _ => return None,
        };
        let has = |modifier| has_modifier(node, place.source, modifier);
        let parameters = Parameters::read(list, place.source);
        let attributes = attribute_names(node, place.source);
        let is_plain = |name: &String| {
            let name = simple_name(name);
            let name = name.strip_suffix("Attribute").unwrap_or(name);
            PLAIN_ATTRIBUTES.contains(&name)
        };
        let text = node_text(name, place.source);
        let contract = child_of_kind(node, "explicit_interface_specifier");
        let contract = contract.and_then(last_named);
        let contract = contract.and_then(|it| self.written(it, place.source).name());
        Some(Named {
            arguments: Some(parameters.count),
            parameters: Some(parameters.types),
            returns,
            is_entry_point: !attributes.iter().all(is_plain)
                || CALLED_BY_NAME.contains(&text)
                || text.starts_with("ShouldSerialize"),
            is_extension: parameters.is_extension,
            // The other part of the class has the code, if there is any.
            is_prototype: has("partial") && node.child_by_field_name("body").is_none(),
            overrides: match contract {
                Some(contract) => Overrides::In(contract),
                None if has("override") => Overrides::Yes,
                None if has("static") => Overrides::No,
                None => Overrides::Unknown,
            },
            ..Named::new(name)
        })
    }

    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        let node = place.node;
        let name = node.child_by_field_name("name");
        let name = name.map(|name| node_text(name, place.source));
        let found = match node.kind() {
            "class_declaration"
            | "enum_declaration"
            | "interface_declaration"
            | "record_declaration"
            | "struct_declaration" => name.map(|name| {
                let bases = child_of_kind(node, "base_list");
                let bases = bases.map(named_children).unwrap_or_default().into_iter();
                let bases = bases.filter(|it| it.kind() != "argument_list");
                // An empty name stands for one that the code does not tell.
                let bases = bases.map(|it| {
                    let ty = it.child_by_field_name("type").unwrap_or(it);
                    self.written(ty, place.source).name().unwrap_or_default()
                });
                TypeDeclaration::class(name, bases.collect())
            }),
            "type_parameter" | "using_directive" => name.map(TypeDeclaration::alias),
            _ => None,
        };
        found.into_iter().collect()
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        let node = place.node;
        let field = |name| node.child_by_field_name(name);
        let is_inferred = |ty: &Node<'_>| ty.kind() == "implicit_type";
        let of = |name: &str| {
            let ty = field("type").filter(|ty| !is_inferred(ty));
            let name = node.child_by_field_name(name).into_iter();
            name.map(|name| Variable::of(name, ty, None))
                .collect::<Vec<_>>()
        };
        match node.kind() {
            "catch_declaration" | "declaration_expression" | "declaration_pattern" => of("name"),
            "foreach_statement" => of("left"),
            "property_declaration" => {
                let properties = of("name").into_iter();
                properties.map(|it| it.field(true)).collect()
            }
            "parameter" => {
                let parameters = of("name").into_iter();
                // The parameters of a class are there in all of it.
                let is_on_type = place.above(1).is_some_and(|it| {
                    matches!(
                        it.kind(),
                        "class_declaration" | "record_declaration" | "struct_declaration"
                    )
                });
                parameters.map(|it| it.field(is_on_type)).collect()
            }
            "variable_declarator" => {
                let declaration = place.parent();
                let ty = declaration.and_then(|it| it.child_by_field_name("type"));
                let is_field = place.above(1).is_some_and(|it| {
                    matches!(it.kind(), "event_field_declaration" | "field_declaration")
                });
                let name = field("name");
                let value = last_named(node).filter(|value| Some(*value) != name);
                let name = name.into_iter();
                name.map(|name| {
                    let ty = ty.filter(|ty| !is_inferred(ty));
                    Variable::of(name, ty, value).field(is_field)
                })
                .collect()
            }
            "implicit_parameter" => vec![Variable::new(node)],
            "from_clause" | "join_clause" | "let_clause" | "recursive_pattern" | "var_pattern" => {
                field("name").map(Variable::new).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        let Some(mut parent) = place.parent() else {
            return Naming::Nothing;
        };
        let mut node = place.node;
        if parent.kind() == "generic_name" {
            node = parent;
            let Some(outer) = place.above(1) else {
                return Naming::Nothing;
            };
            parent = outer;
        }
        let is_field = |name| parent.child_by_field_name(name) == Some(node);
        match parent.kind() {
            "member_access_expression" if is_field("name") => {
                // `base` and `this` have no node with a name.
                let receiver = parent.child_by_field_name("expression");
                receiver.map_or(Naming::Around, Naming::Member)
            }
            "member_binding_expression" => {
                let access = place.nearest(&["conditional_access_expression"]);
                let receiver = access.and_then(|it| it.child_by_field_name("condition"));
                receiver.map_or(Naming::Any, Naming::Member)
            }
            "attribute"
            | "base_list"
            | "explicit_interface_specifier"
            | "name_colon"
            | "namespace_declaration"
            | "qualified_name"
            | "subpattern"
            | "type_argument_list"
            | "type_parameter"
            | "type_parameter_constraints_clause"
            | "using_directive" => Naming::Nothing,
            _ if is_field("type") || is_field("returns") || is_field("name") => Naming::Nothing,
            _ => Naming::Around,
        }
    }

    fn arguments(&self, place: &Place<'_, '_>) -> Option<usize> {
        const PARTS: &[&str] = &[
            "generic_name",
            "member_access_expression",
            "member_binding_expression",
        ];
        let mut callee = place.node;
        for around in place.around.iter().rev() {
            if around.kind() == "invocation_expression" {
                let is_called = around.child_by_field_name("function") == Some(callee);
                let arguments = around.child_by_field_name("arguments")?;
                let arguments = named_children(arguments).into_iter();
                let count = arguments.filter(|it| it.kind() == "argument").count();
                return is_called.then_some(count);
            }
            let is_receiver = around.child_by_field_name("expression") == Some(callee);
            if !PARTS.contains(&around.kind()) || is_receiver {
                return None;
            }
            callee = *around;
        }
        None
    }

    fn value<'t>(&self, expression: Node<'t>, _source: &str) -> Value<'t> {
        let field = |name| expression.child_by_field_name(name);
        let name = |node: Node<'t>| match node.kind() {
            "generic_name" => node.named_child(0),
            _ => Some(node),
        };
        let found = match expression.kind() {
            "base" | "this" => Some(Value::This),
            "identifier" => Some(Value::Name(expression)),
            "generic_name" => name(expression).map(Value::Name),
            "member_access_expression" => {
                let member = field("name").and_then(name);
                match (field("expression"), member) {
                    (Some(receiver), Some(name)) => Some(Value::Member(receiver, name)),
                    _ => None,
                }
            }
            "invocation_expression" => field("function").map(Value::Call),
            "cast_expression" | "object_creation_expression" => field("type").map(Value::Of),
            "as_expression" => field("right").map(Value::Of),
            "parenthesized_expression" | "postfix_unary_expression" => {
                expression.named_child(0).map(Value::Same)
            }
            "interpolated_string_expression" => Some(Value::Outside),
            kind if kind.ends_with("_literal") && kind != "null_literal" => Some(Value::Outside),
            _ => None,
        };
        found.unwrap_or(Value::Unknown)
    }

    fn written(&self, ty: Node<'_>, source: &str) -> Written {
        match ty.kind() {
            "array_type" | "predefined_type" => Written::Outside,
            "identifier" if node_text(ty, source) == "dynamic" => Written::Unknown,
            _ => Written::read(
                ty,
                source,
                &[
                    "alias_qualified_name",
                    "nullable_type",
                    "ref_type",
                    "scoped_type",
                ],
            ),
        }
    }

    fn is_block(&self, kind: &str) -> bool {
        const BLOCKS: &[&str] = &[
            "accessor_declaration",
            "anonymous_method_expression",
            "block",
            "catch_clause",
            "constructor_declaration",
            "conversion_operator_declaration",
            "for_statement",
            "foreach_statement",
            "indexer_declaration",
            "lambda_expression",
            "local_function_statement",
            "method_declaration",
            "operator_declaration",
            "query_expression",
            "switch_expression_arm",
            "switch_section",
            "using_statement",
        ];
        BLOCKS.contains(&kind)
    }
}

struct Parameters {
    types: Vec<String>,
    /// The least and the greatest number of arguments.
    count: (u32, u32),
    is_extension: bool,
}

impl Parameters {
    fn read(list: Node<'_>, source: &str) -> Self {
        let mut read = Self {
            types: Vec::new(),
            count: (0, 0),
            is_extension: false,
        };
        let words = |ty: Node<'_>| {
            let words = node_text(ty, source).split_whitespace();
            words.collect::<Vec<_>>().join(" ")
        };
        for parameter in named_children(list) {
            if parameter.kind() != "parameter" {
                continue;
            }
            let ty = parameter.child_by_field_name("type");
            read.types.extend(ty.map(words));
            let name = parameter.child_by_field_name("name");
            let has_default = last_named(parameter) != name;
            read.count.0 += u32::from(!has_default);
            read.is_extension |= has_modifier(parameter, source, "this");
        }
        read.count.1 = read.types.len() as u32;
        // The grammar has no node for the last one, `params int[] rest`.
        if let Some(rest) = list.child_by_field_name("type") {
            read.types.push(words(rest));
            read.count.1 = u32::MAX;
        }
        // In `cart.Total()`, the cart is no argument.
        read.count.0 -= u32::from(read.is_extension && read.count.0 > 0);
        read
    }
}

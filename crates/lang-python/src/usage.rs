//! Functions and their uses in Python.

mod imports;

use archmonitor_plugin_api::{LanguageId, SourceFile};
use extract_common::usage::{
    bound_in, module_of_file, parse_as_is, Import, ModuleRules, Named, Naming, OutsideTypes, Place,
    PlainNames, Traits, TypeDeclaration, UsageSyntax, Value, Variable, Written,
};
use extract_common::{node_text, Node, Tree};
use std::borrow::Cow;

/// Decorators that let nothing else call a function.
const PLAIN_DECORATORS: &[&str] = &[
    "abstractmethod",
    "cache",
    "cached_property",
    "classmethod",
    "contextmanager",
    "asynccontextmanager",
    "deleter",
    "deprecated",
    "final",
    "getter",
    "lru_cache",
    "no_type_check",
    "overload",
    "override",
    "property",
    "setter",
    "staticmethod",
    "total_ordering",
    "wraps",
];

/// Bases outside of the project that call none of the methods of a class, except those with
/// names such as `__len__`.
const PLAIN_BASES: &[&str] = &[
    "ABC",
    "Enum",
    "Flag",
    "Generic",
    "IntEnum",
    "IntFlag",
    "NamedTuple",
    "Protocol",
    "StrEnum",
    "TypedDict",
    "dict",
    "float",
    "int",
    "list",
    "object",
    "set",
    "str",
    "tuple",
];

/// Functions that a tool for tests calls by their names.
const TEST_FUNCTIONS: &[&str] = &[
    "asyncSetUp",
    "asyncTearDown",
    "setUp",
    "setUpClass",
    "setUpModule",
    "setup",
    "setup_class",
    "setup_function",
    "setup_method",
    "setup_module",
    "tearDown",
    "tearDownClass",
    "tearDownModule",
    "teardown",
    "teardown_class",
    "teardown_function",
    "teardown_method",
    "teardown_module",
];

pub(crate) struct PythonUsage;

impl UsageSyntax for PythonUsage {
    fn language(&self) -> LanguageId {
        LanguageId::python()
    }

    fn traits(&self) -> Traits {
        Traits {
            outside: OutsideTypes::None,
            modules: ModuleRules {
                plain_names: PlainNames::OnlyByImport,
                is_library: |modules, path| {
                    let first = path.first();
                    first.is_some_and(|first| !modules.parts.contains(first))
                },
                ..ModuleRules::default()
            },
            ..Traits::default()
        }
    }

    fn parse<'a>(&self, file: &'a SourceFile) -> Option<(Cow<'a, str>, Tree)> {
        parse_as_is(tree_sitter_python::LANGUAGE.into(), file)
    }

    fn module(&self, file: &SourceFile, _root: Node<'_>) -> Vec<String> {
        module_of_file(file, &["__init__"])
    }

    fn imports(&self, place: &Place<'_, '_>) -> Vec<Import> {
        imports::imports(place)
    }

    fn function<'t>(&self, place: &Place<'t, '_>) -> Option<Named<'t>> {
        let node = place.node;
        if node.kind() != "function_definition" {
            return None;
        }
        let name = node.child_by_field_name("name")?;
        let text = node_text(name, place.source);
        let is_special = text.starts_with("__") && text.ends_with("__");
        let is_test = text.starts_with("test") || text.starts_with("pytest_");
        Some(Named {
            returns: node.child_by_field_name("return_type"),
            is_entry_point: is_special
                || is_test
                || TEST_FUNCTIONS.contains(&text)
                || text == "main"
                || is_registered(place),
            ..Named::new(name)
        })
    }

    fn types(&self, place: &Place<'_, '_>) -> Vec<TypeDeclaration> {
        let node = place.node;
        let text = |field| {
            let name = node.child_by_field_name(field)?;
            Some(node_text(name, place.source))
        };
        let found = match node.kind() {
            "class_definition" => text("name").map(|name| {
                let bases = node.child_by_field_name("superclasses");
                let bases = bases.map(named_children).unwrap_or_default().into_iter();
                let bases = bases.filter(|it| it.kind() != "keyword_argument");
                // An empty name stands for an expression.
                let bases = bases.map(|it| self.base(it, place.source).unwrap_or_default());
                let bases: Vec<String> = bases.collect();
                let is_protocol = bases.iter().any(|base| base == "Protocol");
                let bases = bases.into_iter().filter(|base| !is_plain_base(base));
                if is_protocol {
                    TypeDeclaration::open(name, bases.collect())
                } else {
                    TypeDeclaration::class(name, bases.collect())
                }
            }),
            "aliased_import" => text("alias").map(TypeDeclaration::alias),
            _ => None,
        };
        found.into_iter().collect()
    }

    fn variables<'t>(&self, place: &Place<'t, '_>) -> Vec<Variable<'t>> {
        let node = place.node;
        let field = |name| node.child_by_field_name(name);
        match node.kind() {
            "parameters" | "lambda_parameters" => {
                let parameters = named_children(node).into_iter();
                let untyped = parameters.filter(|it| !it.kind().ends_with("_parameter"));
                untyped.flat_map(bound_in).collect()
            }
            "typed_parameter" => {
                let name = node.named_child(0);
                match name.filter(|it| it.kind() == "identifier") {
                    Some(name) => vec![Variable::of(name, field("type"), None)],
                    None => name.map(bound_in).unwrap_or_default(),
                }
            }
            "typed_default_parameter" => {
                let name = field("name").into_iter();
                name.map(|name| Variable::of(name, field("type"), None))
                    .collect()
            }
            "default_parameter" => field("name").map(bound_in).unwrap_or_default(),
            "assignment" => assigned(place),
            "named_expression" => {
                let name = field("name").into_iter();
                name.map(|name| Variable::of(name, None, field("value")))
                    .collect()
            }
            "augmented_assignment" | "for_statement" | "for_in_clause" => {
                let left = field("left").filter(|it| !is_member(*it));
                left.map(bound_in).unwrap_or_default()
            }
            "as_pattern_target" | "global_statement" | "nonlocal_statement" => named_children(node)
                .into_iter()
                .filter(|it| it.kind() == "identifier")
                .map(Variable::new)
                .collect(),
            "case_pattern" => bound_in(node),
            _ => Vec::new(),
        }
    }

    fn naming<'t>(&self, place: &Place<'t, '_>) -> Naming<'t> {
        let Some(parent) = place.parent() else {
            return Naming::Nothing;
        };
        if place
            .nearest(&["import_from_statement", "import_statement"])
            .is_some()
        {
            let alias = place.nearest(&["aliased_import"]);
            let name = alias.and_then(|it| it.child_by_field_name("name"));
            let is_renamed = name.is_some_and(|it| it.end_byte() == place.node.end_byte());
            return if is_renamed {
                Naming::Renamed
            } else {
                Naming::Mention
            };
        }
        match parent.kind() {
            "attribute" if place.is_field("attribute") => {
                let object = parent.child_by_field_name("object");
                object.map_or(Naming::Any, Naming::Member)
            }
            "keyword_argument" if place.is_field("name") => Naming::Nothing,
            "class_definition" => Naming::Nothing,
            _ => Naming::Free,
        }
    }

    fn value<'t>(&self, expression: Node<'t>, source: &str) -> Value<'t> {
        let field = |name| expression.child_by_field_name(name);
        let found = match expression.kind() {
            "identifier" => Some(match node_text(expression, source) {
                "self" | "cls" => Value::This,
                _ => Value::Name(expression),
            }),
            "attribute" => field("object")
                .zip(field("attribute"))
                .map(|(object, name)| Value::Member(object, name)),
            "call" => field("function").map(Value::Call),
            "await" | "parenthesized_expression" => expression.named_child(0).map(Value::Same),
            "named_expression" => field("value").map(Value::Same),
            _ => None,
        };
        found.unwrap_or(Value::Unknown)
    }

    fn written(&self, ty: Node<'_>, source: &str) -> Written {
        let first = ty.named_child(0);
        match ty.kind() {
            "type" => first.map_or(Written::Unknown, |inner| self.written(inner, source)),
            // `Cart | None`
            "binary_operator" => {
                let parts = named_children(ty).into_iter();
                let mut parts = parts.filter(|it| it.kind() != "none");
                match (parts.next(), parts.next()) {
                    (Some(only), None) => self.written(only, source),
                    _ => Written::Unknown,
                }
            }
            "generic_type" | "subscript" => {
                let name = first.map_or("", |name| node_text(name, source));
                let arguments = ty.named_child(1).map(|it| match it.kind() {
                    "type_parameter" => named_children(it),
                    _ => named_children(ty)[1..].to_vec(),
                });
                let arguments = arguments.unwrap_or_default();
                match arguments[..] {
                    [only] if name.ends_with("Optional") => self.written(only, source),
                    _ => first.map_or(Written::Unknown, |name| self.written(name, source)),
                }
            }
            // `"Cart"`, for a type that comes later.
            "string" => {
                let name = node_text(ty, source).trim_matches(['"', '\'']);
                let name = name.rsplit('.').next().unwrap_or(name);
                let is_name = name.chars().all(|ch| ch.is_alphanumeric() || ch == '_');
                if name == "Self" {
                    Written::Own
                } else if is_name {
                    let (name, inner) = (name.to_string(), Vec::new());
                    Written::Named { name, inner }
                } else {
                    Written::Unknown
                }
            }
            "identifier" if node_text(ty, source) == "Self" => Written::Own,
            _ => Written::read(ty, source, &["attribute"]),
        }
    }

    fn is_block(&self, kind: &str) -> bool {
        matches!(
            kind,
            "class_definition"
                | "dictionary_comprehension"
                | "function_definition"
                | "generator_expression"
                | "lambda"
                | "list_comprehension"
                | "set_comprehension"
        )
    }
}

impl PythonUsage {
    fn base(&self, base: Node<'_>, source: &str) -> Option<String> {
        self.written(base, source).name()
    }
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    node.named_children(&mut node.walk()).collect()
}

fn is_plain_base(name: &str) -> bool {
    let ends = ["Error", "Exception", "Warning"];
    PLAIN_BASES.contains(&name) || ends.iter().any(|end| name.ends_with(end))
}

/// Whether a decorator may hand the function to something that calls it.
fn is_registered(place: &Place<'_, '_>) -> bool {
    let Some(decorated) = place
        .parent()
        .filter(|it| it.kind() == "decorated_definition")
    else {
        return false;
    };
    let mut parts = named_children(decorated).into_iter();
    parts.any(|part| {
        let text = node_text(part, place.source).trim_start_matches('@');
        let name = text.split('(').next().unwrap_or(text).trim();
        let name = name.rsplit('.').next().unwrap_or(name);
        part.kind() == "decorator" && !PLAIN_DECORATORS.contains(&name)
    })
}

fn is_member(node: Node<'_>) -> bool {
    matches!(node.kind(), "attribute" | "subscript")
}

/// The variable or the field that gets a value.
fn assigned<'t>(place: &Place<'t, '_>) -> Vec<Variable<'t>> {
    let field = |name| place.node.child_by_field_name(name);
    let Some(left) = field("left") else {
        return Vec::new();
    };
    let of = |name| Variable::of(name, field("type"), field("right"));
    match left.kind() {
        "identifier" => {
            let is_field = place
                .above(2)
                .is_some_and(|it| it.kind() == "class_definition");
            vec![of(left).field(is_field)]
        }
        "attribute" => {
            let object = left.child_by_field_name("object");
            let is_own = object.is_some_and(|it| node_text(it, place.source) == "self");
            let name = left.child_by_field_name("attribute").filter(|_| is_own);
            name.map(|name| of(name).field(true)).into_iter().collect()
        }
        "subscript" => Vec::new(),
        _ => bound_in(left),
    }
}

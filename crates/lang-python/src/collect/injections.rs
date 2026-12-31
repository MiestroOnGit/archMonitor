//! Collaborators in the parameters of `__init__`, written or generated.

use super::{ClassIdentity, FileCollector};
use crate::syntax::{
    decorator_names, decorators, definition_node, function_name, is_property_decorator,
    keyword_argument, line_of, parameter_name, resolve_alias, Base,
};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, Site, TypeId};
use extract_common::{is_plain_literal, node_text, PlainTypes};
use std::ops::Range;
use tree_sitter::Node;

/// A label with a span only when its type is a contiguous part of the source.
type Collaborator = (String, Option<Range<usize>>);

pub(crate) static PLAIN_TYPES: PlainTypes = PlainTypes {
    values: &[
        "bool",
        "bytearray",
        "bytes",
        "complex",
        "float",
        "int",
        "str",
        "None",
        "Decimal",
        "Fraction",
        "LiteralString",
        "date",
        "datetime",
        "time",
        "timedelta",
    ],
    wrappers: &[
        "dict",
        "frozenset",
        "list",
        "set",
        "tuple",
        "Collection",
        "Dict",
        "Final",
        "FrozenSet",
        "InitVar",
        "Iterable",
        "List",
        "Literal",
        "Mapping",
        "MutableMapping",
        "MutableSequence",
        "Optional",
        "Sequence",
        "Set",
        "Tuple",
        "Union",
    ],
};

/// Base classes whose subclasses list values.
const DATA_BASES: &[&str] = &[
    "Enum",
    "Flag",
    "IntEnum",
    "IntFlag",
    "NamedTuple",
    "StrEnum",
    "TypedDict",
];

impl FileCollector<'_> {
    pub(super) fn emit_init_injection(&mut self, function: Node<'_>, type_id: TypeId) {
        let Some(params) = function.child_by_field_name("parameters") else {
            return;
        };
        let collaborators = init_collaborators(params, self.source);
        self.push_initializer(type_id, collaborators, line_of(function), false);
    }

    /// `@dataclass` writes an `__init__` with the fields as parameters, unless the
    /// class has its own.
    pub(super) fn emit_dataclass_injection(&mut self, class: Node<'_>, identity: &ClassIdentity) {
        if self.function_depth > 0 || !self.has_generated_init(class) {
            return;
        }
        let collaborators = dataclass_collaborators(class, self.source);
        if !collaborators.is_empty() {
            self.push_initializer(identity.id.clone(), collaborators, identity.line, true);
        }
    }

    fn has_generated_init(&self, class: Node<'_>) -> bool {
        self.dataclass_decorator(class).is_some_and(|decorator| {
            !is_init_disabled(decorator, self.source) && !has_own_init(class, self.source)
        })
    }

    fn dataclass_decorator<'n>(&self, class: Node<'n>) -> Option<Node<'n>> {
        let aliases = self.file_aliases();
        decorators(class.parent().unwrap_or(class), self.source)
            .into_iter()
            .find(|(name, _)| simple_name(&resolve_alias(name, &aliases)) == "dataclass")
            .map(|(_, decorator)| decorator)
    }

    /// Enums, named tuples, and a dataclass that only holds data. A dataclass with a
    /// method may be a service.
    pub(super) fn record_data_type(
        &mut self,
        class: Node<'_>,
        name: &str,
        bases: &[Base],
        site: Option<Site>,
    ) {
        let aliases = self.file_aliases();
        let is_data =
            |base: &Base| DATA_BASES.contains(&simple_name(&resolve_alias(&base.name, &aliases)));
        let parts = if bases.iter().any(is_data) {
            Vec::new()
        } else if self.dataclass_decorator(class).is_some() && !has_behavior(class, self.source) {
            let fields = annotated_fields(class, self.source);
            fields
                .into_iter()
                .map(|(_, (ty, bytes))| (ty, bytes.and_then(|range| self.site(range))))
                .collect()
        } else {
            return;
        };
        if let Some(site) = site {
            self.pending
                .data_types
                .declare_with_parts(name, parts, site);
        } else {
            self.pending
                .data_types
                .declare(name, parts.into_iter().map(|(ty, _)| ty).collect());
        }
    }

    fn push_initializer(
        &mut self,
        type_id: TypeId,
        collaborators: Vec<Collaborator>,
        line: u32,
        generated: bool,
    ) {
        let (collaborators, sites): (Vec<_>, _) = collaborators
            .into_iter()
            .filter_map(|(label, range)| {
                let typed = range.is_some();
                let site = range.and_then(|bytes| self.site(bytes));
                if typed
                    && PLAIN_TYPES.holds(&label)
                    && !site
                        .as_ref()
                        .zip(self.links)
                        .is_some_and(|(s, l)| PLAIN_TYPES.has_project_type(&label, s, l))
                {
                    return None;
                }
                Some((label, site))
            })
            .unzip();
        if generated && collaborators.is_empty() {
            return;
        }
        self.pending.injection_sites.push(sites);
        self.facts.injections.push(InjectionFact {
            type_id,
            site: InjectionSite::Initializer,
            collaborator_count: collaborators.len() as u32,
            collaborators,
            file: self.file.relative_path.clone(),
            line,
        });
    }
}

fn init_collaborators(params: Node<'_>, source: &str) -> Vec<Collaborator> {
    let mut cursor = params.walk();
    let collaborators = params
        .named_children(&mut cursor)
        .filter_map(|parameter| parameter_collaborator(parameter, source));
    collaborators.collect()
}

/// The type of a parameter, unless it is a plain value such as `str | None`. Without
/// a type, the default value tells that, and a parameter that has neither may be
/// anything, so its name stands for it.
fn parameter_collaborator(parameter: Node<'_>, source: &str) -> Option<Collaborator> {
    let name = parameter_name(parameter, source).filter(|name| name != "self" && name != "cls")?;
    if let Some(annotation) = parameter.child_by_field_name("type") {
        return Some(written_type(annotation, source));
    }
    let default = parameter.child_by_field_name("value");
    (!default.is_some_and(is_plain_literal)).then_some((name, None))
}

/// The types of the fields that the generated `__init__` takes.
fn dataclass_collaborators(class: Node<'_>, source: &str) -> Vec<Collaborator> {
    let is_parameter = |assignment: &Node<'_>| {
        let value = assignment.child_by_field_name("right");
        !value.is_some_and(|value| is_init_disabled(value, source))
    };
    annotated_fields(class, source)
        .into_iter()
        .filter(|(assignment, _)| is_parameter(assignment))
        .map(|(_, ty)| ty)
        .collect()
}

/// The assignments that declare a field of a dataclass, with its type.
fn annotated_fields<'a>(class: Node<'a>, source: &str) -> Vec<(Node<'a>, Collaborator)> {
    class_statements(class)
        .into_iter()
        .filter(|statement| statement.kind() == "expression_statement")
        .filter_map(|statement| statement.named_child(0))
        .filter_map(|assignment| Some((assignment, assignment.child_by_field_name("type")?)))
        .filter(|(_, ty)| !matches!(outer_name(node_text(*ty, source)), "ClassVar" | "KW_ONLY"))
        .map(|(assignment, ty)| (assignment, written_type(ty, source)))
        .collect()
}

/// Whether instances do something. Properties, factories such as `from_json`, and
/// methods such as `__post_init__` leave a class what it is.
fn has_behavior(class: Node<'_>, source: &str) -> bool {
    let is_neutral = |name: &String| {
        is_property_decorator(name) || matches!(name.as_str(), "classmethod" | "staticmethod")
    };
    class_statements(class).into_iter().any(|statement| {
        let definition = definition_node(statement);
        definition.kind() == "function_definition"
            && !function_name(definition, source).starts_with("__")
            && !decorator_names(statement, source).iter().any(is_neutral)
    })
}

/// `init=False` in `@dataclass(init=False)` or `field(init=False)`.
fn is_init_disabled(call: Node<'_>, source: &str) -> bool {
    keyword_argument(call, "init", source).is_some_and(|value| value.kind() == "false")
}

fn has_own_init(class: Node<'_>, source: &str) -> bool {
    class_statements(class)
        .into_iter()
        .map(definition_node)
        .any(|it| it.kind() == "function_definition" && function_name(it, source) == "__init__")
}

fn class_statements(class: Node<'_>) -> Vec<Node<'_>> {
    let Some(body) = class.child_by_field_name("body") else {
        return Vec::new();
    };
    let mut cursor = body.walk();
    body.named_children(&mut cursor).collect()
}

/// An annotation without the quotes of `"Repo"`. Those in `Literal["on", "off"]` stay,
/// because they hold values.
fn written_type(annotation: Node<'_>, source: &str) -> Collaborator {
    let text = node_text(annotation, source).trim_start_matches(['"', '\'']);
    let (ty, offset) = annotated_type(text.trim_end_matches(['"', '\'']));
    let label = if ty.contains("Literal[") {
        ty.to_string()
    } else {
        // NUL cannot occur in a Python source file. Keep a byte for each
        // inner quote until all type references have been resolved.
        ty.replace(['"', '\''], "\0")
    };
    let start = annotation.end_byte() - text.len() + offset;
    (label, Some(start..start + ty.len()))
}

/// `str` in `Annotated[str, Header()]`, and its offset in the annotation.
fn annotated_type(ty: &str) -> (&str, usize) {
    if outer_name(ty) != "Annotated" {
        return (ty, 0);
    }
    let arguments = ty.split_once('[').map_or("", |(_, arguments)| arguments);
    let arguments = arguments.trim_start();
    let mut depth = 0;
    let end = arguments.find(|ch| {
        match ch {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        ch == ',' && depth == 0
    });
    let first = arguments[..end.unwrap_or(arguments.len())].trim_end();
    (first, ty.len() - arguments.len())
}

/// `Optional` in `typing.Optional[str]`.
fn outer_name(annotation: &str) -> &str {
    let name = annotation.trim_matches(['"', '\'']);
    simple_name(name.split('[').next().unwrap_or(name).trim())
}

fn simple_name(name: &str) -> &str {
    name.rsplit('.').next().unwrap_or(name)
}

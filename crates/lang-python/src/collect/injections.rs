//! Collaborators in the parameters of `__init__`, written or generated.

use super::{ClassIdentity, FileCollector};
use crate::syntax::{
    decorators, definition_node, function_name, keyword_argument, line_of, parameter_name,
    resolve_alias,
};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, TypeId};
use extract_common::{is_plain_literal, node_text, PlainTypes};
use tree_sitter::Node;

static PLAIN_TYPES: PlainTypes = PlainTypes {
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

impl FileCollector<'_> {
    pub(super) fn emit_init_injection(&mut self, function: Node<'_>, type_id: TypeId) {
        let Some(params) = function.child_by_field_name("parameters") else {
            return;
        };
        let collaborators = init_collaborators(params, self.source);
        self.push_initializer(type_id, collaborators, line_of(function));
    }

    /// `@dataclass` writes an `__init__` with the fields as parameters, unless the
    /// class has its own.
    pub(super) fn emit_dataclass_injection(&mut self, class: Node<'_>, identity: &ClassIdentity) {
        if self.function_depth > 0 || !self.has_generated_init(class) {
            return;
        }
        let collaborators = dataclass_collaborators(class, self.source);
        if !collaborators.is_empty() {
            self.push_initializer(identity.id.clone(), collaborators, identity.line);
        }
    }

    fn has_generated_init(&self, class: Node<'_>) -> bool {
        let aliases = self.file_aliases();
        let is_dataclass = |(name, _): &(String, Node<'_>)| {
            resolve_alias(name, &aliases).rsplit('.').next() == Some("dataclass")
        };
        decorators(class.parent().unwrap_or(class), self.source)
            .into_iter()
            .find(is_dataclass)
            .is_some_and(|(_, decorator)| {
                !is_init_disabled(decorator, self.source) && !has_own_init(class, self.source)
            })
    }

    fn push_initializer(&mut self, type_id: TypeId, collaborators: Vec<String>, line: u32) {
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

fn init_collaborators(params: Node<'_>, source: &str) -> Vec<String> {
    let mut cursor = params.walk();
    let names = params
        .named_children(&mut cursor)
        .filter(|parameter| !is_plain_parameter(*parameter, source))
        .filter_map(|parameter| parameter_name(parameter, source))
        .filter(|name| name != "self" && name != "cls");
    names.collect()
}

/// Whether the annotation is a plain value such as `str | None`. Without one, the
/// default value tells it, and a parameter that has neither may be anything.
fn is_plain_parameter(parameter: Node<'_>, source: &str) -> bool {
    match parameter.child_by_field_name("type") {
        Some(annotation) => is_plain_annotation(node_text(annotation, source)),
        None => parameter
            .child_by_field_name("value")
            .is_some_and(is_plain_literal),
    }
}

fn dataclass_collaborators(class: Node<'_>, source: &str) -> Vec<String> {
    class_statements(class)
        .into_iter()
        .filter(|statement| statement.kind() == "expression_statement")
        .filter_map(|statement| statement.named_child(0))
        .filter_map(|assignment| field_collaborator(assignment, source))
        .collect()
}

/// The name of a field that is a parameter of the generated `__init__`.
fn field_collaborator(assignment: Node<'_>, source: &str) -> Option<String> {
    let annotation = node_text(assignment.child_by_field_name("type")?, source);
    let name = node_text(assignment.child_by_field_name("left")?, source);
    let is_parameter = !matches!(outer_name(annotation), "ClassVar" | "KW_ONLY")
        && !assignment
            .child_by_field_name("right")
            .is_some_and(|value| is_init_disabled(value, source));
    (is_parameter && !is_plain_annotation(annotation)).then(|| name.to_string())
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

/// Whether an annotation is a plain value. A quoted one is a type all the same, but
/// the quotes in `Literal["on", "off"]` hold values.
fn is_plain_annotation(annotation: &str) -> bool {
    let ty = annotated_type(annotation.trim_matches(['"', '\'']));
    if ty.contains("Literal[") {
        return PLAIN_TYPES.holds(ty);
    }
    PLAIN_TYPES.holds(&ty.replace(['"', '\''], " "))
}

/// `str` in `Annotated[str, Header()]`.
fn annotated_type(ty: &str) -> &str {
    if outer_name(ty) != "Annotated" {
        return ty;
    }
    let arguments = ty.split_once('[').map_or("", |(_, arguments)| arguments);
    let mut depth = 0;
    let end = arguments.find(|ch| {
        match ch {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        ch == ',' && depth == 0
    });
    arguments[..end.unwrap_or(arguments.len())].trim()
}

/// `Optional` in `typing.Optional[str]`.
fn outer_name(annotation: &str) -> &str {
    let name = annotation.trim_matches(['"', '\'']);
    let name = name.split('[').next().unwrap_or(name).trim();
    name.rsplit('.').next().unwrap_or(name)
}

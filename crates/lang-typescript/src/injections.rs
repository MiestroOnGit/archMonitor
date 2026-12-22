//! Collaborators that constructors take and that a container puts into fields.

use crate::pending::{PendingFacts, WalkCtx};
use crate::syntax::{last_segment, line_of, named_children};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, TypeId};
use extract_common::{is_plain_literal, node_text, PlainTypes};
use tree_sitter::Node;

pub(crate) static PLAIN_TYPES: PlainTypes = PlainTypes {
    values: &[
        "bigint",
        "boolean",
        "false",
        "null",
        "number",
        "string",
        "symbol",
        "true",
        "undefined",
        "Boolean",
        "Date",
        "Number",
        "String",
    ],
    wrappers: &[
        "Array",
        "Map",
        "Partial",
        "Readonly",
        "ReadonlyArray",
        "ReadonlyMap",
        "ReadonlySet",
        "Record",
        "Set",
        "readonly",
    ],
};

pub(crate) fn collect_injections(
    class: Node<'_>,
    source: &str,
    type_id: &TypeId,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let members = class.child_by_field_name("body").map(named_children);
    for member in members.unwrap_or_default() {
        let (site, collaborators) = match member.kind() {
            "method_definition" if is_constructor(member, source) => (
                InjectionSite::Constructor,
                constructor_params(member, source),
            ),
            "public_field_definition" => (InjectionSite::Field, injected_field(member, source)),
            _ => continue,
        };
        if site == InjectionSite::Field && collaborators.is_empty() {
            continue;
        }
        pending.injections.push(InjectionFact {
            type_id: type_id.clone(),
            site,
            collaborator_count: collaborators.len() as u32,
            collaborators,
            file: ctx.file.clone(),
            line: line_of(member),
        });
    }
}

fn is_constructor(method: Node<'_>, source: &str) -> bool {
    method
        .child_by_field_name("name")
        .is_some_and(|name| node_text(name, source) == "constructor")
}

fn constructor_params(constructor: Node<'_>, source: &str) -> Vec<String> {
    let parameters = constructor
        .child_by_field_name("parameters")
        .map(named_children);
    parameters
        .unwrap_or_default()
        .into_iter()
        .filter(|parameter| !is_plain(*parameter, source))
        .filter_map(|parameter| parameter_label(parameter, source))
        .collect()
}

fn parameter_label(parameter: Node<'_>, source: &str) -> Option<String> {
    if !matches!(
        parameter.kind(),
        "required_parameter" | "optional_parameter"
    ) {
        return None;
    }
    let pattern = parameter.child_by_field_name("pattern")?;
    (pattern.kind() != "this").then(|| label(parameter, pattern, source))
}

/// The type as written, or the name of a declaration without a type.
fn label(declaration: Node<'_>, name: Node<'_>, source: &str) -> String {
    let ty = declaration.child_by_field_name("type");
    let text = node_text(ty.unwrap_or(name), source);
    text.trim_start_matches(':').trim().to_string()
}

/// Whether the type is a plain value such as `string[]`. Without a type, the
/// default value tells it, and a parameter that has neither may be anything.
fn is_plain(declaration: Node<'_>, source: &str) -> bool {
    match declaration.child_by_field_name("type") {
        Some(ty) => PLAIN_TYPES.holds(node_text(ty, source)),
        None => declaration
            .child_by_field_name("value")
            .is_some_and(is_plain_literal),
    }
}

/// `@Inject() repo: Repo`, or each call in `store = inject(Store)`.
fn injected_field(field: Node<'_>, source: &str) -> Vec<String> {
    if is_plain(field, source) {
        return Vec::new();
    }
    if has_inject_decorator(field, source) {
        let name = field.child_by_field_name("name");
        return name
            .map(|name| label(field, name, source))
            .into_iter()
            .collect();
    }
    let mut tokens = Vec::new();
    if let Some(value) = field.child_by_field_name("value") {
        collect_inject_calls(value, source, &mut tokens);
    }
    tokens
}

fn has_inject_decorator(field: Node<'_>, source: &str) -> bool {
    named_children(field)
        .into_iter()
        .filter(|child| child.kind() == "decorator")
        .filter_map(|decorator| decorator.named_child(0))
        .map(|it| it.child_by_field_name("function").unwrap_or(it))
        .any(|name| {
            matches!(
                last_segment(node_text(name, source)).as_str(),
                "Inject" | "inject"
            )
        })
}

/// Angular's `inject(Token)`, also inside another call. A function in the value runs
/// later, outside the injection context.
fn collect_inject_calls(node: Node<'_>, source: &str, tokens: &mut Vec<String>) {
    if matches!(
        node.kind(),
        "arrow_function" | "function_expression" | "class"
    ) {
        return;
    }
    if let Some(token) = inject_token(node, source) {
        tokens.push(token);
        return;
    }
    for child in named_children(node) {
        collect_inject_calls(child, source, tokens);
    }
}

fn inject_token(call: Node<'_>, source: &str) -> Option<String> {
    if call.kind() != "call_expression" {
        return None;
    }
    let function = call.child_by_field_name("function")?;
    if node_text(function, source) != "inject" {
        return None;
    }
    let token = call.child_by_field_name("arguments")?.named_child(0)?;
    Some(node_text(token, source).to_string())
}

/// Adds an enum, an interface, or a type alias to the types that may carry data. The
/// members of an interface are its parts, so one with a method is no data.
pub(crate) fn record_data_type(node: Node<'_>, source: &str, pending: &mut PendingFacts) {
    let parts = match node.kind() {
        "enum_declaration" => Some(Vec::new()),
        "interface_declaration" => interface_members(node, source),
        _ => node
            .child_by_field_name("value")
            .map(|value| vec![node_text(value, source).to_string()]),
    };
    let name = node.child_by_field_name("name");
    if let Some((name, parts)) = name.zip(parts) {
        pending.data_types.declare(node_text(name, source), parts);
    }
}

/// `None` when the interface is empty or gets members from another one.
fn interface_members(interface: Node<'_>, source: &str) -> Option<Vec<String>> {
    let extends = |child: &Node<'_>| child.kind() == "extends_type_clause";
    if named_children(interface).iter().any(extends) {
        return None;
    }
    let body = interface.child_by_field_name("body")?;
    let members: Vec<String> = named_children(body)
        .into_iter()
        .filter(|member| member.kind() != "comment")
        .map(|member| node_text(member, source).to_string())
        .collect();
    (!members.is_empty()).then_some(members)
}

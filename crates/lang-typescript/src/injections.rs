//! Collaborators that constructors take and that a container puts into fields.

use crate::pending::{PendingFacts, WalkCtx};
use crate::syntax::{last_segment, line_of, named_children};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, TypeId};
use extract_common::{is_plain_literal, node_text, PlainTypes};
use tree_sitter::Node;

static PLAIN_TYPES: PlainTypes = PlainTypes {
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
        .filter_map(|parameter| parameter_name(parameter, source))
        .collect()
}

fn parameter_name(parameter: Node<'_>, source: &str) -> Option<String> {
    if !matches!(
        parameter.kind(),
        "required_parameter" | "optional_parameter"
    ) {
        return None;
    }
    let pattern = parameter.child_by_field_name("pattern")?;
    (pattern.kind() != "this").then(|| node_text(pattern, source).to_string())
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
            .map(|name| node_text(name, source).to_string())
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

//! Collaborators that constructors take and that a container puts into fields.

use crate::heritage::type_ref;
use crate::pending::{PendingFacts, WalkCtx};
use crate::syntax::{last_segment, line_of, named_children};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, Site, TypeId};
use extract_common::{is_plain_literal, node_text, PlainTypes};
use std::ops::Range;
use tree_sitter::Node;

/// The label as written, with a range only when it names a type or injection token.
type Collaborator = (String, Option<Range<usize>>);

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
                constructor_params(member, source, ctx),
            ),
            "public_field_definition" => {
                (InjectionSite::Field, injected_field(member, source, ctx))
            }
            _ => continue,
        };
        if site == InjectionSite::Field && collaborators.is_empty() {
            continue;
        }
        let (collaborators, sites): (Vec<_>, _) = collaborators
            .into_iter()
            .map(|(label, range)| (label, range.and_then(|bytes| ctx.site(bytes))))
            .unzip();
        pending.injection_sites.push(sites);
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

fn constructor_params(constructor: Node<'_>, source: &str, ctx: &WalkCtx) -> Vec<Collaborator> {
    let parameters = constructor
        .child_by_field_name("parameters")
        .map(named_children);
    parameters
        .unwrap_or_default()
        .into_iter()
        .filter(|parameter| !is_plain(*parameter, source, ctx))
        .filter_map(|parameter| parameter_label(parameter, source))
        .collect()
}

fn parameter_label(parameter: Node<'_>, source: &str) -> Option<Collaborator> {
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
fn label(declaration: Node<'_>, name: Node<'_>, source: &str) -> Collaborator {
    let Some(ty) = declaration.child_by_field_name("type") else {
        return (node_text(name, source).to_string(), None);
    };
    let text = node_text(ty, source).trim_start_matches(':').trim_start();
    let start = ty.end_byte() - text.len();
    let label = text.trim_end();
    (label.to_string(), Some(start..start + label.len()))
}

/// Whether the type is a plain value such as `string[]`. Without a type, the
/// default value tells it, and a parameter that has neither may be anything.
fn is_plain(declaration: Node<'_>, source: &str, ctx: &WalkCtx) -> bool {
    match declaration.child_by_field_name("type") {
        Some(ty) => PLAIN_TYPES.holds(node_text(ty, source)) && !has_project_type(ty, source, ctx),
        None => declaration
            .child_by_field_name("value")
            .is_some_and(is_plain_literal),
    }
}

/// An imported service can be named `Map` or `Date`. Keep it until all project
/// declarations are available to distinguish data from services.
fn has_project_type(ty: Node<'_>, source: &str, ctx: &WalkCtx) -> bool {
    let Some(links) = ctx.links else { return false };
    let Some(site) = ctx.site(ty.byte_range()) else {
        return false;
    };
    PLAIN_TYPES.has_project_type(node_text(ty, source), &site, links)
}

/// `@Inject() repo: Repo`, or each call in `store = inject(Store)`.
fn injected_field(field: Node<'_>, source: &str, ctx: &WalkCtx) -> Vec<Collaborator> {
    if is_plain(field, source, ctx) {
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
fn collect_inject_calls(node: Node<'_>, source: &str, tokens: &mut Vec<Collaborator>) {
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

fn inject_token(call: Node<'_>, source: &str) -> Option<Collaborator> {
    if call.kind() != "call_expression" {
        return None;
    }
    let function = call.child_by_field_name("function")?;
    if node_text(function, source) != "inject" {
        return None;
    }
    let token = call.child_by_field_name("arguments")?.named_child(0)?;
    Some((
        node_text(token, source).to_string(),
        Some(token.byte_range()),
    ))
}

/// Adds an enum, an interface, or a type alias to the types that may carry data. The
/// members of an interface are its parts, so one with a method is no data.
pub(crate) fn record_data_type(
    node: Node<'_>,
    source: &str,
    ctx: &WalkCtx,
    pending: &mut PendingFacts,
) {
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let site = ctx.site(name.byte_range());
    let mut parts = Vec::new();
    let mut inherited = false;
    match node.kind() {
        "enum_declaration" => {}
        "interface_declaration" => {
            let Some(body) = node.child_by_field_name("body") else {
                return;
            };
            parts.extend(
                named_children(body)
                    .into_iter()
                    .filter(|n| n.kind() != "comment"),
            );
            if let Some(clause) = named_children(node)
                .into_iter()
                .find(|n| n.kind() == "extends_type_clause")
            {
                if !linked_bases(clause, source, ctx, &mut parts) {
                    return;
                }
                inherited = true;
            }
            if parts.is_empty() {
                return;
            }
        }
        _ => {
            let Some(value) = node.child_by_field_name("value") else {
                return;
            };
            parts.push(value);
            if let Some(alias) = site
                .as_ref()
                .filter(|_| node.child_by_field_name("type_parameters").is_none())
            {
                if let Some(target) = simple_reference(value, source, ctx) {
                    pending
                        .data_types
                        .note_alias(&ctx.file, node_text(name, source));
                    pending.aliases.push((alias.clone(), target));
                }
            }
        }
    }
    let text = node_text(name, source);
    let parts = parts.into_iter().map(|node| {
        (
            node_text(node, source).to_string(),
            ctx.site(node.byte_range()),
        )
    });
    match site {
        None => pending
            .data_types
            .declare(text, parts.map(|part| part.0).collect()),
        Some(site) if inherited => pending.data_types.declare_inherited(parts.collect(), site),
        Some(site) => pending
            .data_types
            .declare_with_parts(text, parts.collect(), site),
    }
}

fn simple_reference(node: Node<'_>, source: &str, ctx: &WalkCtx) -> Option<Site> {
    if !matches!(node.kind(), "type_identifier" | "nested_type_identifier") {
        return None;
    }
    type_ref(node, source, ctx)?.1
}

/// Preserve the current source-only decision when any parent is unknown.
fn linked_bases<'a>(
    clause: Node<'a>,
    source: &str,
    ctx: &WalkCtx,
    parts: &mut Vec<Node<'a>>,
) -> bool {
    let Some(links) = ctx.links else { return false };
    let bases = named_children(clause);
    if bases.is_empty()
        || bases.iter().any(|base| {
            simple_reference(*base, source, ctx).is_none_or(|site| {
                links
                    .parts(&site, archmonitor_plugin_api::LinkUse::Injection, false)
                    .is_empty()
            })
        })
    {
        return false;
    }
    parts.extend(bases);
    true
}

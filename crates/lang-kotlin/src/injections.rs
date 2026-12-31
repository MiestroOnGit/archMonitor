//! Collaborators passed to constructors and injected into properties.

use crate::syntax::{
    annotation_names, child_of_kind, has_modifier, line_of, named_children, type_name,
};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, LanguageFacts, Site, TypeId};
use extract_common::{node_text, PlainTypes};
use std::path::Path;
use tree_sitter::Node;

pub(crate) struct FileText<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) sites: &'a mut Vec<Vec<Option<Site>>>,
}

pub(crate) static PLAIN_TYPES: PlainTypes = PlainTypes {
    values: &[
        "Any",
        "BigDecimal",
        "BigInteger",
        "Boolean",
        "Byte",
        "Char",
        "CharSequence",
        "Double",
        "Float",
        "Int",
        "Long",
        "Nothing",
        "Number",
        "Short",
        "String",
        "UByte",
        "UInt",
        "ULong",
        "UShort",
        "Unit",
        "BooleanArray",
        "ByteArray",
        "CharArray",
        "DoubleArray",
        "FloatArray",
        "IntArray",
        "LongArray",
        "ShortArray",
        "Date",
        "Duration",
        "Instant",
        "LocalDate",
        "LocalDateTime",
        "LocalTime",
        "OffsetDateTime",
        "ZonedDateTime",
    ],
    wrappers: &[
        "Array",
        "Collection",
        "Iterable",
        "List",
        "Map",
        "MutableList",
        "MutableMap",
        "MutableSet",
        "Set",
        "in",
        "out",
    ],
};

const INJECT_ANNOTATIONS: &[&str] = &["Inject", "Autowired", "Resource"];

/// Constructors that list the parts of a value instead of collaborators.
const VALUE_CLASS_MODIFIERS: &[&str] = &["data", "value", "enum", "annotation"];

pub(crate) fn collect_injections(
    node: Node<'_>,
    type_id: &TypeId,
    text: &mut FileText<'_>,
    facts: &mut LanguageFacts,
) {
    let is_value = is_value_class(node, text.source);
    let primary = child_of_kind(node, "primary_constructor")
        .and_then(|constructor| child_of_kind(constructor, "class_parameters"));
    if let Some(parameters) = primary.filter(|_| !is_value) {
        push_constructor(parameters, type_id, text, facts);
    }
    let members = child_of_kind(node, "class_body")
        .map(named_children)
        .unwrap_or_default();
    for member in members {
        match member.kind() {
            "secondary_constructor" if !is_value => {
                if let Some(parameters) = child_of_kind(member, "function_value_parameters") {
                    push_constructor(parameters, type_id, text, facts);
                }
            }
            "property_declaration" => push_injected_property(member, type_id, text, facts),
            "function_declaration" => push_injected_function(member, type_id, text, facts),
            _ => {}
        }
    }
}

pub(crate) fn is_value_class(node: Node<'_>, source: &str) -> bool {
    VALUE_CLASS_MODIFIERS
        .iter()
        .any(|modifier| has_modifier(node, modifier, source))
}

fn push_constructor(
    parameters: Node<'_>,
    type_id: &TypeId,
    text: &mut FileText<'_>,
    facts: &mut LanguageFacts,
) {
    let collaborators = parameter_collaborators(parameters, text.source);
    push(
        InjectionSite::Constructor,
        collaborators,
        parameters,
        type_id,
        text,
        facts,
    );
}

fn parameter_collaborators<'a>(parameters: Node<'a>, source: &str) -> Vec<Node<'a>> {
    named_children(parameters)
        .into_iter()
        .filter(|item| matches!(item.kind(), "class_parameter" | "parameter"))
        .filter_map(|item| collaborator_type(item, source))
        .collect()
}

fn push_injected_property(
    property: Node<'_>,
    type_id: &TypeId,
    text: &mut FileText<'_>,
    facts: &mut LanguageFacts,
) {
    let setter = child_of_kind(property, "setter");
    let injected = is_injected(property, text.source)
        || setter.is_some_and(|setter| is_injected(setter, text.source));
    let ty = child_of_kind(property, "variable_declaration")
        .and_then(|variable| collaborator_type(variable, text.source));
    if let Some(name) = ty.filter(|_| injected) {
        push(
            InjectionSite::Field,
            vec![name],
            property,
            type_id,
            text,
            facts,
        );
    }
}

/// A function such as `@Inject fun connect(repo: Repo)`. Its parameters add to the
/// type like injected properties do.
fn push_injected_function(
    function: Node<'_>,
    type_id: &TypeId,
    text: &mut FileText<'_>,
    facts: &mut LanguageFacts,
) {
    if !is_injected(function, text.source) {
        return;
    }
    let collaborators = child_of_kind(function, "function_value_parameters")
        .map(|parameters| parameter_collaborators(parameters, text.source))
        .unwrap_or_default();
    if !collaborators.is_empty() {
        push(
            InjectionSite::Field,
            collaborators,
            function,
            type_id,
            text,
            facts,
        );
    }
}

fn is_injected(member: Node<'_>, source: &str) -> bool {
    annotation_names(member, source)
        .iter()
        .any(|name| INJECT_ANNOTATIONS.contains(&name.as_str()))
}

/// The declared type as written, unless it carries a value, as `Int` and
/// `List<String>` do.
fn collaborator_type<'a>(node: Node<'a>, source: &str) -> Option<Node<'a>> {
    named_children(node)
        .into_iter()
        .find(|child| type_name(*child, source).is_some())
        .filter(|ty| !PLAIN_TYPES.holds(node_text(*ty, source)))
}

fn push(
    site: InjectionSite,
    types: Vec<Node<'_>>,
    node: Node<'_>,
    type_id: &TypeId,
    text: &mut FileText<'_>,
    facts: &mut LanguageFacts,
) {
    let sites = types
        .iter()
        .map(|ty| Some(Site::new(text.file, ty.byte_range())));
    text.sites.push(sites.collect());
    facts.injections.push(InjectionFact {
        type_id: type_id.clone(),
        site,
        collaborator_count: types.len() as u32,
        collaborators: types
            .into_iter()
            .map(|ty| node_text(ty, text.source).to_string())
            .collect(),
        file: text.file.to_path_buf(),
        line: line_of(node),
    });
}

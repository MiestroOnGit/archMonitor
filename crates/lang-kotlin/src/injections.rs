//! Collaborators passed to constructors and injected into properties.

use crate::syntax::{
    annotation_names, child_of_kind, has_modifier, line_of, named_children, type_name,
};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, LanguageFacts, TypeId};
use std::path::Path;
use tree_sitter::Node;

#[derive(Clone, Copy)]
pub(crate) struct FileText<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
}

const PLAIN_TYPES: &[&str] = &[
    "Any",
    "Boolean",
    "Byte",
    "Char",
    "CharSequence",
    "Double",
    "Float",
    "Int",
    "Long",
    "Nothing",
    "Short",
    "String",
    "UByte",
    "UInt",
    "ULong",
    "UShort",
    "Unit",
];

const INJECT_ANNOTATIONS: &[&str] = &["Inject", "Autowired", "Resource"];

/// Constructors that list the parts of a value instead of collaborators.
const VALUE_CLASS_MODIFIERS: &[&str] = &["data", "value", "enum", "annotation"];

pub(crate) fn collect_injections(
    node: Node<'_>,
    type_id: &TypeId,
    text: FileText<'_>,
    facts: &mut LanguageFacts,
) {
    let is_value = VALUE_CLASS_MODIFIERS
        .iter()
        .any(|modifier| has_modifier(node, modifier, text.source));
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
            _ => {}
        }
    }
}

fn push_constructor(
    parameters: Node<'_>,
    type_id: &TypeId,
    text: FileText<'_>,
    facts: &mut LanguageFacts,
) {
    let collaborators = named_children(parameters)
        .into_iter()
        .filter(|item| matches!(item.kind(), "class_parameter" | "parameter"))
        .filter_map(|item| declared_type(item, text.source))
        .filter(|name| !PLAIN_TYPES.contains(&name.as_str()))
        .collect();
    push(
        InjectionSite::Constructor,
        collaborators,
        parameters,
        type_id,
        text,
        facts,
    );
}

fn push_injected_property(
    property: Node<'_>,
    type_id: &TypeId,
    text: FileText<'_>,
    facts: &mut LanguageFacts,
) {
    let injected = annotation_names(property, text.source)
        .iter()
        .any(|name| INJECT_ANNOTATIONS.contains(&name.as_str()));
    let ty = child_of_kind(property, "variable_declaration")
        .and_then(|variable| declared_type(variable, text.source));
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

fn declared_type(node: Node<'_>, source: &str) -> Option<String> {
    named_children(node)
        .into_iter()
        .find_map(|child| type_name(child, source))
}

fn push(
    site: InjectionSite,
    collaborators: Vec<String>,
    node: Node<'_>,
    type_id: &TypeId,
    text: FileText<'_>,
    facts: &mut LanguageFacts,
) {
    facts.injections.push(InjectionFact {
        type_id: type_id.clone(),
        site,
        collaborator_count: collaborators.len() as u32,
        collaborators,
        file: text.file.to_path_buf(),
        line: line_of(node),
    });
}

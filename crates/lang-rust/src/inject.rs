use crate::paths::{children, is_constructor_name, line_of, named_children, UseItem};
use crate::pending::{Collected, PendingInjection};
use extract_common::{node_text, Node};
use std::path::Path;

pub(crate) fn collect_impl_injections(
    body: Node<'_>,
    source: &str,
    file: &Path,
    module: &str,
    collected: &mut Collected,
    type_path: &[String],
    aliases: &[UseItem],
) {
    let Some(type_name) = type_path.last().map(String::as_str) else {
        return;
    };
    let site = InjectionSite {
        source,
        file,
        module,
        type_name,
        type_path,
        aliases,
    };
    for child in children(body) {
        record_constructor(child, collected, &site);
    }
}

struct InjectionSite<'a> {
    source: &'a str,
    file: &'a Path,
    module: &'a str,
    type_name: &'a str,
    type_path: &'a [String],
    aliases: &'a [UseItem],
}

fn record_constructor(child: Node<'_>, collected: &mut Collected, site: &InjectionSite<'_>) {
    if !is_function_item(child) {
        return;
    }
    let Some(name) = constructor_name(child, site.source) else {
        return;
    };
    if !is_constructor_name(name) {
        return;
    }
    let Some(parameters) = child.child_by_field_name("parameters") else {
        return;
    };
    collected.injections.push(PendingInjection {
        from_module: site.module.to_string(),
        type_name: site.type_name.to_string(),
        type_path: site.type_path.to_vec(),
        aliases: site.aliases.to_vec(),
        collaborators: constructor_collaborators(parameters, site.source),
        file: site.file.to_path_buf(),
        line: line_of(child),
    });
}

fn is_function_item(child: Node<'_>) -> bool {
    child.kind() == "function_item" || child.kind() == "function_signature_item"
}

fn constructor_name<'a>(child: Node<'_>, source: &'a str) -> Option<&'a str> {
    child
        .child_by_field_name("name")
        .map(|name_node| node_text(name_node, source))
}

fn constructor_collaborators(parameters: Node<'_>, source: &str) -> Vec<String> {
    let mut collaborators = Vec::new();
    for child in named_children(parameters) {
        if let Some(collaborator) = parameter_collaborator(child, source) {
            collaborators.push(collaborator);
        }
    }
    collaborators
}

fn parameter_collaborator(child: Node<'_>, source: &str) -> Option<String> {
    if child.kind() != "parameter" {
        return None;
    }
    if is_self_parameter(child, source) {
        return None;
    }
    Some(parameter_type_text(child, source))
}

fn is_self_parameter(child: Node<'_>, source: &str) -> bool {
    let Some(pattern) = child.child_by_field_name("pattern") else {
        return false;
    };
    pattern.kind() == "self" || node_text(pattern, source) == "self"
}

fn parameter_type_text(child: Node<'_>, source: &str) -> String {
    child
        .child_by_field_name("type")
        .map(|ty| node_text(ty, source).trim().to_string())
        .unwrap_or_else(|| "_".to_string())
}

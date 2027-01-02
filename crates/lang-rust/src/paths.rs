pub(crate) mod build;
mod gates;
pub(crate) mod signatures;
pub(crate) mod visibility;

pub(crate) use self::gates::gated_children;
use archmonitor_plugin_api::{slash_path, Site};
use extract_common::{node_text, Node};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UseItem {
    pub segments: Vec<String>,
    pub alias: Option<String>,
    pub wildcard: bool,
}

pub fn line_of(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

pub fn children<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

pub fn named_children<'a>(node: Node<'a>) -> Vec<Node<'a>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

pub fn path_attr(attr_item: Node<'_>, source: &str) -> Option<String> {
    let text = node_text(attr_item, source);
    let marker = "path";
    let idx = text.find(marker)?;
    let rest = text[idx + marker.len()..].trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let quote = rest.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let rest = &rest[quote.len_utf8()..];
    let end = rest.find(quote)?;
    Some(rest[..end].to_string())
}

pub fn path_segments(node: Node<'_>, source: &str) -> Vec<String> {
    match node.kind() {
        "identifier" | "type_identifier" | "crate" | "self" | "super" | "metavariable" => {
            vec![node_text(node, source).to_string()]
        }
        "scoped_identifier" | "scoped_type_identifier" => {
            let mut segments = Vec::new();
            if let Some(path) = node.child_by_field_name("path") {
                segments.extend(path_segments(path, source));
            }
            if let Some(name) = node.child_by_field_name("name") {
                segments.push(node_text(name, source).to_string());
            }
            segments
        }
        "generic_type" => node
            .child_by_field_name("type")
            .map(|inner| path_segments(inner, source))
            .unwrap_or_default(),
        "bracketed_type" => named_children(node)
            .into_iter()
            .next()
            .map(|inner| path_segments(inner, source))
            .unwrap_or_default(),
        _ => {
            let text = node_text(node, source).trim();
            if text.is_empty() {
                Vec::new()
            } else {
                text.split("::")
                    .map(|part| {
                        part.split('<')
                            .next()
                            .unwrap_or(part)
                            .trim()
                            .trim_start_matches('&')
                            .trim()
                            .to_string()
                    })
                    .filter(|part| !part.is_empty())
                    .collect()
            }
        }
    }
}

pub fn type_path_segments(node: Node<'_>, source: &str) -> Vec<String> {
    match node.kind() {
        "reference_type" | "pointer_type" | "dynamic_type" | "abstract_type" | "bounded_type" => {
            for child in named_children(node) {
                let segments = type_path_segments(child, source);
                if !segments.is_empty() {
                    return segments;
                }
            }
            Vec::new()
        }
        "generic_type" => node
            .child_by_field_name("type")
            .map(|inner| type_path_segments(inner, source))
            .unwrap_or_default(),
        _ => path_segments(node, source),
    }
}

/// The identifier of a type, excluding its qualifier and generic arguments.
pub fn type_site(file: &Path, node: Node<'_>) -> Option<Site> {
    match node.kind() {
        "type_identifier" => Some(Site::new(file, node.byte_range())),
        "scoped_type_identifier" => type_site(file, node.child_by_field_name("name")?),
        "generic_type" | "reference_type" => type_site(file, node.child_by_field_name("type")?),
        _ => None,
    }
}

pub fn collect_use_items<'a>(
    node: Node<'a>,
    source: &str,
    prefix: &[Node<'a>],
    out: &mut Vec<(UseItem, Vec<std::ops::Range<usize>>)>,
) {
    let mut path = prefix.to_vec();
    match node.kind() {
        "use_declaration" => {
            if let Some(argument) = node.child_by_field_name("argument") {
                collect_use_items(argument, source, prefix, out);
            }
            return;
        }
        "use_list" => {
            for child in named_children(node) {
                collect_use_items(child, source, prefix, out);
            }
            return;
        }
        "scoped_use_list" => {
            path.extend(node.child_by_field_name("path"));
            if let Some(list) = node.child_by_field_name("list") {
                collect_use_items(list, source, &path, out);
            }
            return;
        }
        "use_as_clause" => path.extend(node.child_by_field_name("path")),
        "use_wildcard" => path.extend(named_children(node)),
        "self" if !prefix.is_empty() => {}
        _ => path.push(node),
    }
    let mut segments = Vec::new();
    let mut ranges = Vec::new();
    for part in path {
        segments.extend(path_segments(part, source));
        use_ranges(part, &mut ranges);
    }
    let alias = node
        .child_by_field_name("alias")
        .map(|name| node_text(name, source).to_string());
    let wildcard = node.kind() == "use_wildcard";
    if !segments.is_empty() || wildcard {
        if segments.len() != ranges.len() {
            ranges.clear()
        }
        out.push((
            UseItem {
                segments,
                alias,
                wildcard,
            },
            ranges,
        ));
    }
}

fn use_ranges(node: Node<'_>, out: &mut Vec<std::ops::Range<usize>>) {
    if node.kind() == "scoped_identifier" {
        if let Some(path) = node.child_by_field_name("path") {
            use_ranges(path, out)
        }
        if let Some(name) = node.child_by_field_name("name") {
            out.push(name.byte_range())
        }
    } else {
        out.push(node.byte_range())
    }
}

pub fn raw_use_target(item: &UseItem) -> String {
    let mut target = item.segments.join("::");
    if item.wildcard {
        if !target.is_empty() {
            target.push_str("::");
        }
        target.push('*');
    }
    target
}

pub fn is_constructor_name(name: &str) -> bool {
    name == "new" || name.starts_with("from_")
}

pub fn rust_crate_name(package_name: &str) -> String {
    package_name.replace('-', "_")
}

pub fn split_module_path(path: &str) -> Vec<String> {
    if path.is_empty() {
        Vec::new()
    } else {
        path.split("::").map(str::to_string).collect()
    }
}

pub fn join_module_path(parts: &[String]) -> String {
    parts.join("::")
}

pub fn parent_module_path(path: &str) -> Option<String> {
    path.rsplit_once("::").map(|(parent, _)| parent.to_string())
}

pub fn normalize_rel(path: &Path) -> PathBuf {
    let slash = slash_path(path);
    let trimmed = slash.trim_start_matches("./");
    PathBuf::from(trimmed)
}

/// Only forward a generic alias when every parameter passes through
/// unchanged and in order. A substitution needs more than a name link.
pub fn transparent_alias(alias: Node<'_>, ty: Node<'_>, source: &str) -> bool {
    let Some(params) = alias.child_by_field_name("type_parameters") else {
        return matches!(ty.kind(), "type_identifier" | "scoped_type_identifier");
    };
    if ty.kind() != "generic_type" || ty.has_error() {
        return false;
    }
    let Some(args) = ty.child_by_field_name("type_arguments") else {
        return false;
    };
    let parameters = named_children(params);
    let arguments = named_children(args);
    !parameters.is_empty()
        && parameters.len() == arguments.len()
        && parameters.into_iter().zip(arguments).all(|(param, arg)| {
            param.kind() == "type_parameter"
                && arg.kind() == "type_identifier"
                && node_text(param, source) == node_text(arg, source)
        })
}

//! Literal include! and local, zero-argument macro_rules! loads.
//! A pattern whose expansion we cannot select stays unresolved.
use super::{discover_mods_in_file, path_attr_file, Load, ModItem, ModScope};
use crate::index::{ModEdge, ModuleIndex};
use crate::paths::{gated_children, line_of, named_children, path_attr};
use archmonitor_plugin_api::SourceFile;
use extract_common::{node_text, parse_source, walk_named, Node};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub(super) fn record(
    index: &mut ModuleIndex,
    files: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
    relative: &Path,
    item: ModItem,
) {
    let file = item
        .path_attr
        .as_deref()
        .and_then(|path| path_attr_file(relative.parent()?, path, files));
    if let Some(file) = &file {
        if !index.files.contains_key(file) {
            index.assign_file(file, &item.parent_module);
        }
        discover_mods_in_file(index, files[file], &item.parent_module, files, visited);
    }
    index.mod_edges.push(ModEdge {
        from_module: item.parent_module.clone(),
        from_file: relative.into(),
        child_module: item.parent_module,
        child_file: file,
        line: item.line,
        raw_target: item.name,
        gated: item.gated,
    });
}

pub(super) fn collect(node: Node<'_>, scope: ModScope<'_>, out: &mut Vec<ModItem>) {
    let source = scope.source;
    if !source.contains("include") && !source.contains("macro_rules") {
        return;
    }
    let mut calls = Vec::new();
    let mut definitions = Vec::new();
    for (child, gated) in gated_children(node, source) {
        let gated = scope.gated || gated;
        match child.kind() {
            "mod_item" | "ERROR" => (),
            "macro_definition" => definitions.push((child, gated)),
            _ => walk_named(child, &mut |node| {
                if node.kind() == "macro_invocation" {
                    calls.push((node, gated));
                }
            }),
        }
    }
    for &(call, gated) in &calls {
        if macro_name(call, source) == Some("include") {
            out.push(include(call, ModScope { gated, ..scope }));
        }
    }
    for (definition, gated) in definitions {
        let Some(name) = definition.child_by_field_name("name") else {
            continue;
        };
        let name = node_text(name, source);
        let sites: Vec<_> = calls
            .iter()
            .filter(|(node, _)| {
                node.start_byte() > definition.end_byte()
                    && macro_name(*node, source) == Some(name)
                    && empty_call(*node)
            })
            .copied()
            .collect();
        let rules: Vec<_> = named_children(definition)
            .into_iter()
            .filter(|node| node.kind() == "macro_rule")
            .collect();
        for &rule in &rules {
            let plain = rules.len() == 1
                && rule
                    .child_by_field_name("left")
                    .is_some_and(|pattern| pattern.named_child_count() == 0);
            let sites = if plain { sites.as_slice() } else { &[] };
            literal_body(rule, ModScope { gated, ..scope }, sites, out);
        }
    }
}

fn macro_name<'a>(node: Node<'_>, source: &'a str) -> Option<&'a str> {
    Some(node_text(node.child_by_field_name("macro")?, source))
}

fn empty_call(call: Node<'_>) -> bool {
    named_children(call)
        .iter()
        .any(|node| node.kind() == "token_tree" && node.named_child_count() == 0)
}

fn include(call: Node<'_>, scope: ModScope<'_>) -> ModItem {
    let path = named_children(call)
        .into_iter()
        .find(|node| node.kind() == "token_tree")
        .and_then(|tree| literal_path(tree, scope.source));
    ModItem {
        name: path.as_ref().map_or_else(
            || "include!(unresolved expansion)".to_string(),
            |path| format!("include!(\"{path}\")"),
        ),
        parent_module: scope.module.into(),
        line: line_of(call),
        load: Load::Include,
        path_attr: path,
        gated: scope.gated,
    }
}

fn literal_path(tree: Node<'_>, source: &str) -> Option<String> {
    let [arg] = *named_children(tree).as_slice() else {
        return None;
    };
    let text = node_text(arg, source);
    let path = match arg.kind() {
        "string_literal" if !text.contains('\\') => text.strip_prefix('"')?.strip_suffix('"')?,
        "raw_string_literal" => text.get(text.find('"')? + 1..text.rfind('"')?)?,
        _ => return None,
    };
    Some(path.to_owned())
}

fn literal_body(
    rule: Node<'_>,
    scope: ModScope<'_>,
    calls: &[(Node<'_>, bool)],
    out: &mut Vec<ModItem>,
) {
    let Some(body) = rule.child_by_field_name("right") else {
        return;
    };
    let text = node_text(body, scope.source);
    if !text.contains("mod") && !text.contains("include") {
        return;
    }
    let Some(source) = text.get(1..text.len().saturating_sub(1)) else {
        return;
    };
    let Ok(tree) = parse_source(tree_sitter_rust::LANGUAGE.into(), source) else {
        return;
    };
    let mut path = None;
    for (node, gated) in gated_children(tree.root_node(), source) {
        if node.kind() == "attribute_item" {
            path = path_attr(node, source);
            continue;
        }
        let Some(mut item) = literal_item(node, ModScope { source, ..scope }, path.take()) else {
            continue;
        };
        item.gated |= gated;
        if calls.is_empty() || source.contains('$') || tree.root_node().has_error() {
            let target = match item.load {
                Load::Module => format!("mod {}", item.name),
                _ => item.name,
            };
            item.name = format!("unresolved macro expansion: {target}");
            item.load = Load::Uncertain;
            item.path_attr = None;
            item.line += line_of(body) - 1;
            out.push(item);
            continue;
        }
        for &(site, gated) in calls {
            out.push(ModItem {
                line: line_of(site),
                gated: item.gated || gated,
                ..item.clone()
            });
        }
    }
}

fn literal_item(node: Node<'_>, scope: ModScope<'_>, path: Option<String>) -> Option<ModItem> {
    if node.kind() == "mod_item" && node.child_by_field_name("body").is_none() {
        let name = node_text(node.child_by_field_name("name")?, scope.source);
        return Some(ModItem {
            name: name.into(),
            parent_module: scope.module.into(),
            line: line_of(node),
            path_attr: path,
            load: Load::Module,
            gated: scope.gated,
        });
    }
    let call = if node.kind() == "expression_statement" {
        node.named_child(0)?
    } else {
        node
    };
    (call.kind() == "macro_invocation" && macro_name(call, scope.source) == Some("include"))
        .then(|| include(call, scope))
}

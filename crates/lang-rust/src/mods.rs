mod loads;

use crate::index::{ModEdge, ModuleIndex};
use crate::paths::{gated_children, line_of, normalize_rel, path_attr};
use archmonitor_plugin_api::{slash_path, SourceFile};
use extract_common::{node_text, parse_source, Node};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
enum Load {
    Module,
    Inline,
    Include,
    Uncertain,
}

#[derive(Clone, Debug)]
struct ModItem {
    name: String,
    parent_module: String,
    load: Load,
    path_attr: Option<String>,
    line: u32,
    gated: bool,
}

/// The module and gate that items of a file inherit.
#[derive(Clone, Copy)]
struct ModScope<'a> {
    source: &'a str,
    module: &'a str,
    gated: bool,
}

pub(crate) fn discover_mods_in_file(
    index: &mut ModuleIndex,
    file: &SourceFile,
    module: &str,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
) {
    let relative = normalize_rel(&file.relative_path);
    if !visited.insert(relative.clone()) {
        return;
    }
    let Some(pending) = pending_mod_items(file, module) else {
        return;
    };
    for item in pending {
        record_mod_item(index, file_map, visited, &relative, item);
    }
}

pub(crate) fn loads(file: &SourceFile) -> Vec<(u32, String)> {
    pending_mod_items(file, "")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| match item.load {
            Load::Module => Some((item.line, format!("mod {}", item.name))),
            Load::Include => Some((item.line, item.name)),
            _ => None,
        })
        .collect()
}

fn pending_mod_items(file: &SourceFile, module: &str) -> Option<Vec<ModItem>> {
    let language: extract_common::Language = tree_sitter_rust::LANGUAGE.into();
    let tree = parse_source(language, &file.contents).ok()?;
    let mut pending = Vec::new();
    let scope = ModScope {
        source: &file.contents,
        module,
        gated: false,
    };
    collect_mod_items(tree.root_node(), scope, &mut pending);
    Some(pending)
}

fn record_mod_item(
    index: &mut ModuleIndex,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
    relative: &Path,
    item: ModItem,
) {
    match item.load {
        Load::Inline => record_inline_mod(index, relative, item),
        Load::Module => record_file_mod(index, file_map, visited, relative, item),
        Load::Include | Load::Uncertain => loads::record(index, file_map, visited, relative, item),
    }
}

fn record_inline_mod(index: &mut ModuleIndex, relative: &Path, item: ModItem) {
    let child = format!("{}::{}", item.parent_module, item.name);
    index.ensure_module(
        &child,
        Some(item.parent_module.clone()),
        relative.to_path_buf(),
        Some(relative),
    );
    index.mod_edges.push(ModEdge {
        from_module: item.parent_module,
        from_file: relative.to_path_buf(),
        child_module: child,
        child_file: Some(relative.to_path_buf()),
        line: item.line,
        raw_target: format!("mod {}", item.name),
        gated: item.gated,
    });
}

fn record_file_mod(
    index: &mut ModuleIndex,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
    relative: &Path,
    item: ModItem,
) {
    let child_file = resolve_mod_file(relative, &item.name, item.path_attr.as_deref(), file_map);
    let child_module = format!("{}::{}", item.parent_module, item.name);
    register_child_module(
        index,
        file_map,
        visited,
        relative,
        &child_module,
        &item,
        &child_file,
    );
    index.mod_edges.push(ModEdge {
        from_module: item.parent_module,
        from_file: relative.to_path_buf(),
        child_module,
        child_file,
        line: item.line,
        raw_target: format!("mod {}", item.name),
        gated: item.gated,
    });
}

fn register_child_module(
    index: &mut ModuleIndex,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
    relative: &Path,
    child_module: &str,
    item: &ModItem,
    child_file: &Option<PathBuf>,
) {
    if let Some(child_file) = child_file.clone() {
        attach_child_file(
            index,
            file_map,
            visited,
            child_module,
            &item.parent_module,
            child_file,
        );
        return;
    }
    index.ensure_module(
        child_module,
        Some(item.parent_module.clone()),
        relative.to_path_buf(),
        None,
    );
}

fn attach_child_file(
    index: &mut ModuleIndex,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
    child_module: &str,
    parent_module: &str,
    child_file: PathBuf,
) {
    index.ensure_module(
        child_module,
        Some(parent_module.to_string()),
        child_file.clone(),
        Some(&child_file),
    );
    index.assign_file(&child_file, child_module);
    if let Some(child_source) = file_map.get(&child_file) {
        discover_mods_in_file(index, child_source, child_module, file_map, visited);
    }
}

fn collect_mod_items(node: Node<'_>, scope: ModScope<'_>, out: &mut Vec<ModItem>) {
    loads::collect(node, scope, out);
    let mut path_override = None;
    for (child, gated) in gated_children(node, scope.source) {
        let gated = scope.gated || gated;
        path_override = visit_mod_child(child, ModScope { gated, ..scope }, out, path_override);
    }
}

fn visit_mod_child(
    child: Node<'_>,
    scope: ModScope<'_>,
    out: &mut Vec<ModItem>,
    path_override: Option<String>,
) -> Option<String> {
    match child.kind() {
        "attribute_item" => path_attr(child, scope.source).or(path_override),
        "mod_item" => {
            record_collected_mod(child, scope, out, path_override);
            None
        }
        "ERROR" => {
            collect_mod_items(child, scope, out);
            None
        }
        _ => visit_other_mod_child(child, scope, out, path_override),
    }
}

fn record_collected_mod(
    child: Node<'_>,
    scope: ModScope<'_>,
    out: &mut Vec<ModItem>,
    path_override: Option<String>,
) {
    let Some(name_node) = child.child_by_field_name("name") else {
        return;
    };
    let name = node_text(name_node, scope.source).to_string();
    let body = child.child_by_field_name("body");
    let inner = format!("{}::{name}", scope.module);
    out.push(ModItem {
        name,
        parent_module: scope.module.to_string(),
        load: if body.is_some() {
            Load::Inline
        } else {
            Load::Module
        },
        path_attr: path_override,
        line: line_of(child),
        gated: scope.gated,
    });
    if let Some(body) = body {
        let module = inner.as_str();
        collect_mod_items(body, ModScope { module, ..scope }, out);
    }
}

fn visit_other_mod_child(
    child: Node<'_>,
    scope: ModScope<'_>,
    out: &mut Vec<ModItem>,
    path_override: Option<String>,
) -> Option<String> {
    if child.is_error() || (child.has_error() && child.kind() != "mod_item") {
        collect_mod_items(child, scope, out);
    }
    if is_comment(child) {
        path_override
    } else {
        None
    }
}

fn is_comment(child: Node<'_>) -> bool {
    child.kind() == "line_comment" || child.kind() == "block_comment"
}

pub fn resolve_mod_file(
    current_file: &Path,
    name: &str,
    path_attr: Option<&str>,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
) -> Option<PathBuf> {
    let dir = current_file.parent().unwrap_or(Path::new(""));
    if let Some(path_attr) = path_attr {
        return path_attr_file(dir, path_attr, file_map);
    }
    sibling_mod_file(current_file, dir, name, file_map)
}

fn path_attr_file(
    dir: &Path,
    path_attr: &str,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
) -> Option<PathBuf> {
    let mut candidate = dir.to_path_buf();
    for part in Path::new(path_attr).components() {
        match part {
            std::path::Component::CurDir => (),
            std::path::Component::Normal(name) => candidate.push(name),
            std::path::Component::ParentDir if candidate.pop() => (),
            _ => return None,
        }
    }
    if file_map.contains_key(&candidate) {
        Some(candidate)
    } else {
        None
    }
}

fn sibling_mod_file(
    current_file: &Path,
    dir: &Path,
    name: &str,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
) -> Option<PathBuf> {
    mod_child_dirs(current_file, dir)
        .iter()
        .flat_map(|dir| [format!("{name}.rs"), format!("{name}/mod.rs")].map(|file| dir.join(file)))
        .map(|candidate| normalize_rel(&candidate))
        .find(|candidate| file_map.contains_key(candidate))
}

/// Directories that may hold the modules of a file, most likely first.
fn mod_child_dirs(current_file: &Path, dir: &Path) -> Vec<PathBuf> {
    let stem = current_file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let own_dir = dir.join(stem);
    if matches!(stem, "lib" | "main" | "mod") {
        vec![dir.to_path_buf()]
    } else if is_target_root(dir) {
        // `tests/common.rs` is a crate of its own, or a module of `tests/a.rs`.
        vec![dir.to_path_buf(), own_dir]
    } else {
        vec![own_dir]
    }
}

/// Cargo compiles each file directly in these directories as its own crate, so
/// `mod common;` in `tests/a.rs` names `tests/common/mod.rs`.
fn is_target_root(dir: &Path) -> bool {
    let slash = slash_path(dir);
    if slash == "src/bin" || slash.ends_with("/src/bin") {
        return true;
    }
    let mut parts = slash.rsplit('/');
    let is_target_dir = matches!(parts.next(), Some("tests" | "benches" | "examples"));
    is_target_dir && !parts.any(|part| part == "src")
}

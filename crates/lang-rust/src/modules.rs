use crate::cargo::{crate_for_file, CrateTarget};
use crate::paths::{children, join_module_path, line_of, parent_module_path, path_attr};
use archmonitor_plugin_api::{slash_path, LanguageId, PackageFact, PackageId, SourceFile};
use extract_common::{node_text, parse_source, Node};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct ModuleInfo {
    pub name: String,
    pub parent: Option<String>,
    pub path: PathBuf,
    pub files: BTreeSet<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct FileModule {
    pub module: String,
}

#[derive(Clone, Debug)]
pub struct ModEdge {
    pub from_module: String,
    pub from_file: PathBuf,
    pub child_module: String,
    pub child_file: Option<PathBuf>,
    pub line: u32,
    pub raw_target: String,
}

#[derive(Clone, Debug, Default)]
pub struct ModuleIndex {
    pub modules: BTreeMap<String, ModuleInfo>,
    pub files: BTreeMap<PathBuf, FileModule>,
    pub crate_names: BTreeSet<String>,
    pub crate_roots: BTreeMap<String, String>,
    pub mod_edges: Vec<ModEdge>,
}

impl ModuleIndex {
    pub fn package_id(name: &str) -> PackageId {
        PackageId::new(&LanguageId::rust(), name)
    }

    pub fn ensure_module(
        &mut self,
        name: &str,
        parent: Option<String>,
        path: PathBuf,
        file: Option<&Path>,
    ) {
        let entry = self.modules.entry(name.to_string()).or_insert_with(|| ModuleInfo {
            name: name.to_string(),
            parent: parent.clone(),
            path: path.clone(),
            files: BTreeSet::new(),
        });
        if entry.parent.is_none() {
            entry.parent = parent;
        }
        if let Some(file) = file {
            entry.files.insert(file.to_path_buf());
        }
    }

    pub fn assign_file(&mut self, file: &Path, module: &str) {
        self.files.insert(
            file.to_path_buf(),
            FileModule {
                module: module.to_string(),
            },
        );
        if let Some(info) = self.modules.get_mut(module) {
            info.files.insert(file.to_path_buf());
        }
    }

    pub fn file_module(&self, file: &Path) -> Option<&FileModule> {
        self.files.get(file)
    }

    pub fn package_facts(&self) -> Vec<PackageFact> {
        self.modules
            .values()
            .map(|module| PackageFact {
                id: Self::package_id(&module.name),
                name: module.name.clone(),
                language: LanguageId::rust(),
                path: module.path.clone(),
                parent: module.parent.as_ref().map(|parent| Self::package_id(parent)),
                files: module.files.iter().cloned().collect(),
            })
            .collect()
    }
}

pub fn build_module_index(crates: &[CrateTarget], files: &[SourceFile]) -> ModuleIndex {
    let mut index = ModuleIndex::default();
    let file_map: BTreeMap<PathBuf, &SourceFile> = files
        .iter()
        .map(|file| (normalize_rel(&file.relative_path), file))
        .collect();
    let rust_paths: Vec<PathBuf> = file_map.keys().cloned().collect();

    let mut visited = BTreeSet::new();
    for target in crates {
        index.crate_names.insert(target.crate_name.clone());
        index
            .crate_roots
            .insert(target.root_module.clone(), target.crate_name.clone());
        index.ensure_module(
            &target.root_module,
            None,
            target.root_file.clone(),
            Some(&target.root_file),
        );
        index.assign_file(&target.root_file, &target.root_module);
        if let Some(file) = file_map.get(&target.root_file) {
            discover_mods_in_file(
                &mut index,
                file,
                &target.root_module,
                target,
                &file_map,
                &mut visited,
            );
        }
    }

    for file in files {
        let relative = normalize_rel(&file.relative_path);
        if index.files.contains_key(&relative) {
            continue;
        }
        if let Some(target) = crate_for_file(crates, &relative) {
            if let Some(inferred) = infer_module_from_path(target, &relative) {
                let parent = parent_module_path(&inferred);
                index.ensure_module(
                    &inferred,
                    parent,
                    relative.clone(),
                    Some(&relative),
                );
                index.assign_file(&relative, &inferred);
                discover_mods_in_file(
                    &mut index,
                    file,
                    &inferred,
                    target,
                    &file_map,
                    &mut visited,
                );
            }
        }
    }

    let _ = rust_paths;
    index
}

fn discover_mods_in_file(
    index: &mut ModuleIndex,
    file: &SourceFile,
    module: &str,
    target: &CrateTarget,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
) {
    let relative = normalize_rel(&file.relative_path);
    if !visited.insert(relative.clone()) {
        return;
    }
    let language: extract_common::Language = tree_sitter_rust::LANGUAGE.into();
    let Ok(tree) = parse_source(language, &file.contents) else {
        return;
    };
    let mut pending = Vec::new();
    collect_mod_items(
        tree.root_node(),
        &file.contents,
        module,
        &relative,
        &mut pending,
    );
    for item in pending {
        if item.inline {
            let child = format!("{}::{}", item.parent_module, item.name);
            index.ensure_module(
                &child,
                Some(item.parent_module.clone()),
                relative.clone(),
                Some(&relative),
            );
            index.mod_edges.push(ModEdge {
                from_module: item.parent_module.clone(),
                from_file: relative.clone(),
                child_module: child,
                child_file: Some(relative.clone()),
                line: item.line,
                raw_target: format!("mod {}", item.name),
            });
            continue;
        }

        let child_file = resolve_mod_file(
            &relative,
            &item.name,
            item.path_attr.as_deref(),
            file_map,
        );
        let child_module = format!("{}::{}", item.parent_module, item.name);
        if let Some(child_file) = child_file.clone() {
            index.ensure_module(
                &child_module,
                Some(item.parent_module.clone()),
                child_file.clone(),
                Some(&child_file),
            );
            index.assign_file(&child_file, &child_module);
            if let Some(child_source) = file_map.get(&child_file) {
                discover_mods_in_file(
                    index,
                    child_source,
                    &child_module,
                    target,
                    file_map,
                    visited,
                );
            }
        } else {
            index.ensure_module(
                &child_module,
                Some(item.parent_module.clone()),
                relative.clone(),
                None,
            );
        }
        index.mod_edges.push(ModEdge {
            from_module: item.parent_module,
            from_file: relative.clone(),
            child_module,
            child_file,
            line: item.line,
            raw_target: format!("mod {}", item.name),
        });
    }
}

#[derive(Clone, Debug)]
struct ModItem {
    name: String,
    parent_module: String,
    inline: bool,
    path_attr: Option<String>,
    line: u32,
}

fn collect_mod_items(
    node: Node<'_>,
    source: &str,
    module: &str,
    _file: &Path,
    out: &mut Vec<ModItem>,
) {
    let mut path_override = None;
    for child in children(node) {
        match child.kind() {
            "attribute_item" => {
                if let Some(path) = path_attr(child, source) {
                    path_override = Some(path);
                }
            }
            "mod_item" => {
                let Some(name_node) = child.child_by_field_name("name") else {
                    path_override = None;
                    continue;
                };
                let name = node_text(name_node, source).to_string();
                let inline = child.child_by_field_name("body").is_some();
                out.push(ModItem {
                    name: name.clone(),
                    parent_module: module.to_string(),
                    inline,
                    path_attr: path_override.take(),
                    line: line_of(child),
                });
                if inline {
                    if let Some(body) = child.child_by_field_name("body") {
                        collect_mod_items(
                            body,
                            source,
                            &format!("{module}::{name}"),
                            _file,
                            out,
                        );
                    }
                }
            }
            "ERROR" => {
                collect_mod_items(child, source, module, _file, out);
                path_override = None;
            }
            _ => {
                if child.is_error() || (child.has_error() && child.kind() != "mod_item") {
                    collect_mod_items(child, source, module, _file, out);
                }
                if child.kind() != "line_comment" && child.kind() != "block_comment" {
                    path_override = None;
                }
            }
        }
    }
}

pub fn resolve_mod_file(
    current_file: &Path,
    name: &str,
    path_attr: Option<&str>,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
) -> Option<PathBuf> {
    let dir = current_file.parent().unwrap_or(Path::new(""));
    if let Some(path_attr) = path_attr {
        let candidate = normalize_rel(&dir.join(path_attr));
        if file_map.contains_key(&candidate) {
            return Some(candidate);
        }
        return None;
    }

    let stem = current_file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let file_name = current_file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    let child_dir = if matches!(file_name, "lib.rs" | "main.rs" | "mod.rs") {
        dir.to_path_buf()
    } else {
        dir.join(stem)
    };

    let as_file = normalize_rel(&child_dir.join(format!("{name}.rs")));
    if file_map.contains_key(&as_file) {
        return Some(as_file);
    }
    let as_mod = normalize_rel(&child_dir.join(name).join("mod.rs"));
    if file_map.contains_key(&as_mod) {
        return Some(as_mod);
    }
    None
}

fn infer_module_from_path(target: &CrateTarget, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(&target.manifest_dir).unwrap_or(file);
    let slash = slash_path(relative);
    let without_src = slash.strip_prefix("src/").unwrap_or(&slash);
    if without_src == "lib.rs" || without_src == "main.rs" {
        return Some(target.root_module.clone());
    }
    if let Some(rest) = without_src.strip_prefix("bin/") {
        let stem = rest.strip_suffix(".rs")?;
        return Some(format!("{}::bin::{stem}", target.root_module));
    }
    let trimmed = without_src.strip_suffix(".rs")?;
    let trimmed = trimmed.strip_suffix("/mod").unwrap_or(trimmed);
    if trimmed.is_empty() {
        return Some(target.root_module.clone());
    }
    let parts: Vec<String> = trimmed.split('/').map(str::to_string).collect();
    Some(format!(
        "{}::{}",
        target.root_module,
        join_module_path(&parts)
    ))
}

pub fn normalize_rel(path: &Path) -> PathBuf {
    let slash = slash_path(path);
    let trimmed = slash.trim_start_matches("./");
    PathBuf::from(trimmed)
}

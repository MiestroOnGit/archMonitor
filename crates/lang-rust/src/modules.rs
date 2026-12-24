use crate::cargo::crate_for_file;
use crate::crate_target::CrateTarget;
use crate::index::ModuleIndex;
use crate::mods::discover_mods_in_file;
use crate::paths::{join_module_path, normalize_rel, parent_module_path};
use archmonitor_plugin_api::{slash_path, SourceFile};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub fn build_module_index(crates: &[CrateTarget], files: &[SourceFile]) -> ModuleIndex {
    let mut index = ModuleIndex::default();
    let file_map: BTreeMap<PathBuf, &SourceFile> = files
        .iter()
        .map(|file| (normalize_rel(&file.relative_path), file))
        .collect();
    let mut visited = BTreeSet::new();
    for target in crates {
        register_crate_root(&mut index, target, &file_map, &mut visited);
    }
    assign_unindexed_files(&mut index, crates, files, &file_map, &mut visited);
    index.test_files = test_files(&index, crates);
    index
}

/// Files that no chain of `mod` items without a test gate leads to. A file that
/// no `mod` names is not one of them, because nothing says how it is compiled.
fn test_files(index: &ModuleIndex, crates: &[CrateTarget]) -> BTreeSet<PathBuf> {
    let mut children: BTreeMap<&Path, Vec<&Path>> = BTreeMap::new();
    let mut declared = BTreeSet::new();
    for edge in &index.mod_edges {
        let Some(child) = edge
            .child_file
            .as_deref()
            .filter(|it| *it != edge.from_file)
        else {
            continue;
        };
        declared.insert(child);
        if !edge.gated {
            children.entry(&edge.from_file).or_default().push(child);
        }
    }
    let roots: BTreeSet<&Path> = crates.iter().map(|it| it.root_file.as_path()).collect();
    let files = index.files.keys().map(PathBuf::as_path);
    let mut open: Vec<&Path> = files
        .filter(|file| roots.contains(file) || !declared.contains(file))
        .collect();
    let mut production = BTreeSet::new();
    while let Some(file) = open.pop() {
        if production.insert(file) {
            open.extend(children.get(file).into_iter().flatten());
        }
    }
    let gated = declared.iter().filter(|file| !production.contains(*file));
    gated.map(|file| file.to_path_buf()).collect()
}

fn register_crate_root(
    index: &mut ModuleIndex,
    target: &CrateTarget,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
) {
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
        discover_mods_in_file(index, file, &target.root_module, file_map, visited);
    }
}

fn assign_unindexed_files(
    index: &mut ModuleIndex,
    crates: &[CrateTarget],
    files: &[SourceFile],
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
) {
    // Shallow files first: `tests/api.rs` owns the `mod common;` that names
    // `tests/common/mod.rs`, so it must be read before that file is guessed at.
    let mut by_depth: Vec<&SourceFile> = files.iter().collect();
    by_depth.sort_by_key(|file| file.relative_path.components().count());
    for file in by_depth {
        assign_unindexed_file(index, crates, file, file_map, visited);
    }
}

fn assign_unindexed_file(
    index: &mut ModuleIndex,
    crates: &[CrateTarget],
    file: &SourceFile,
    file_map: &BTreeMap<PathBuf, &SourceFile>,
    visited: &mut BTreeSet<PathBuf>,
) {
    let relative = normalize_rel(&file.relative_path);
    if index.files.contains_key(&relative) {
        return;
    }
    let Some(target) = crate_for_file(crates, &relative) else {
        return;
    };
    let Some(inferred) = infer_module_from_path(target, &relative) else {
        return;
    };
    let parent = parent_module_path(&inferred);
    if !index.modules.contains_key(&inferred) {
        index.unowned.insert(inferred.clone());
    }
    index.ensure_module(&inferred, parent, relative.clone(), Some(&relative));
    index.assign_file(&relative, &inferred);
    discover_mods_in_file(index, file, &inferred, file_map, visited);
}

fn infer_module_from_path(target: &CrateTarget, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(&target.manifest_dir).unwrap_or(file);
    let slash = slash_path(relative);
    let without_src = slash.strip_prefix("src/").unwrap_or(&slash);
    if without_src == "lib.rs" || without_src == "main.rs" {
        return Some(target.root_module.clone());
    }
    if let Some(module) = bin_module_from_path(target, without_src) {
        return Some(module);
    }
    nested_module_from_path(target, without_src)
}

fn bin_module_from_path(target: &CrateTarget, without_src: &str) -> Option<String> {
    let rest = without_src.strip_prefix("bin/")?;
    let stem = rest.strip_suffix(".rs")?;
    Some(format!("{}::bin::{stem}", target.root_module))
}

fn nested_module_from_path(target: &CrateTarget, without_src: &str) -> Option<String> {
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

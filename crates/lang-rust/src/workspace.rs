use crate::manifest::{read_manifest, WorkspaceSection};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn select_manifests(project_root: &Path, manifests: &[PathBuf]) -> BTreeSet<PathBuf> {
    let workspace_roots = workspace_roots(manifests);
    if workspace_roots.is_empty() {
        return manifests.iter().cloned().collect();
    }
    let mut selected = BTreeSet::new();
    for workspace_manifest in &workspace_roots {
        selected.insert(workspace_manifest.clone());
        add_workspace_members(project_root, workspace_manifest, &mut selected);
    }
    add_standalone_manifests(project_root, manifests, &workspace_roots, &mut selected);
    selected
}

fn workspace_roots(manifests: &[PathBuf]) -> Vec<PathBuf> {
    let mut workspace_roots = Vec::new();
    for manifest in manifests {
        if is_workspace_manifest(manifest) {
            workspace_roots.push(manifest.clone());
        }
    }
    workspace_roots
}

fn is_workspace_manifest(manifest: &Path) -> bool {
    read_manifest(manifest)
        .ok()
        .is_some_and(|parsed| parsed.workspace.is_some())
}

fn add_workspace_members(
    project_root: &Path,
    workspace_manifest: &Path,
    selected: &mut BTreeSet<PathBuf>,
) {
    let Ok(parsed) = read_manifest(workspace_manifest) else {
        return;
    };
    let Some(workspace) = parsed.workspace else {
        return;
    };
    select_members(project_root, workspace_manifest, &workspace, selected);
}

fn select_members(
    project_root: &Path,
    workspace_manifest: &Path,
    workspace: &WorkspaceSection,
    selected: &mut BTreeSet<PathBuf>,
) {
    let workspace_dir = workspace_manifest.parent().unwrap_or(project_root);
    for member in expand_members(workspace_dir, &workspace.members) {
        maybe_select_member(workspace_dir, &workspace.exclude, member, selected);
    }
}

fn maybe_select_member(
    workspace_dir: &Path,
    exclude: &[String],
    member: PathBuf,
    selected: &mut BTreeSet<PathBuf>,
) {
    if member_excluded(workspace_dir, exclude, &member) {
        return;
    }
    let member_manifest = member.join("Cargo.toml");
    if member_manifest.is_file() {
        selected.insert(member_manifest);
    }
}

fn member_excluded(workspace_dir: &Path, exclude: &[String], member: &Path) -> bool {
    exclude
        .iter()
        .any(|pattern| member_matches(workspace_dir, pattern, member))
}

fn add_standalone_manifests(
    project_root: &Path,
    manifests: &[PathBuf],
    workspace_roots: &[PathBuf],
    selected: &mut BTreeSet<PathBuf>,
) {
    for manifest in manifests {
        if selected.contains(manifest) {
            continue;
        }
        if is_standalone(project_root, manifest, workspace_roots) {
            selected.insert(manifest.clone());
        }
    }
}

fn is_standalone(project_root: &Path, manifest: &Path, workspace_roots: &[PathBuf]) -> bool {
    !workspace_roots
        .iter()
        .any(|root| inside_workspace(project_root, manifest, root))
}

fn inside_workspace(project_root: &Path, manifest: &Path, root: &Path) -> bool {
    manifest.starts_with(root.parent().unwrap_or(project_root)) && manifest != root
}

fn expand_members(workspace_dir: &Path, members: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for member in members {
        if member.contains('*') {
            out.extend(expand_glob(workspace_dir, member));
        } else {
            out.push(workspace_dir.join(member));
        }
    }
    out
}

fn expand_glob(workspace_dir: &Path, pattern: &str) -> Vec<PathBuf> {
    if let Some(prefix) = pattern.strip_suffix("/*") {
        return expand_star_glob(workspace_dir, prefix);
    }
    if let Some(prefix) = pattern.strip_suffix("/**") {
        let mut out = Vec::new();
        collect_crate_dirs(&workspace_dir.join(prefix), &mut out);
        return out;
    }
    vec![workspace_dir.join(pattern.replace('*', ""))]
}

fn expand_star_glob(workspace_dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let dir = star_glob_dir(workspace_dir, prefix);
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        push_crate_dir(entry.path(), &mut out);
    }
    out
}

fn star_glob_dir(workspace_dir: &Path, prefix: &str) -> PathBuf {
    if prefix.is_empty() || prefix == "." {
        workspace_dir.to_path_buf()
    } else {
        workspace_dir.join(prefix)
    }
}

fn push_crate_dir(path: PathBuf, out: &mut Vec<PathBuf>) {
    if path.is_dir() && path.join("Cargo.toml").is_file() {
        out.push(path);
    }
}

fn collect_crate_dirs(dir: &Path, out: &mut Vec<PathBuf>) {
    if dir.join("Cargo.toml").is_file() {
        out.push(dir.to_path_buf());
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        collect_child_crate_dir(entry.path(), out);
    }
}

fn collect_child_crate_dir(path: PathBuf, out: &mut Vec<PathBuf>) {
    if path.is_dir() {
        collect_crate_dirs(&path, out);
    }
}

fn member_matches(workspace_dir: &Path, pattern: &str, member: &Path) -> bool {
    if pattern.contains('*') {
        return expand_glob(workspace_dir, pattern)
            .iter()
            .any(|path| path == member);
    }
    member_relative(workspace_dir, member) == pattern
}

fn member_relative(workspace_dir: &Path, member: &Path) -> String {
    member
        .strip_prefix(workspace_dir)
        .unwrap_or(member)
        .to_string_lossy()
        .replace('\\', "/")
}

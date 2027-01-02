mod glob;
mod members;
mod path_deps;

use self::members::member_dirs;
use self::path_deps::{path_dependency_dirs, Inherited};
pub(crate) mod references;
use crate::manifest::{read_manifest, WorkspaceSection};
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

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

/// Select the members as Cargo finds them: the root package, each directory
/// that `members` names, and the path dependencies of all of these.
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
    let workspace_dir = workspace_manifest.parent().unwrap_or(project_root);
    let inherited = Inherited::read(workspace_manifest);
    let excluded = Excluded::of(&workspace);
    // Directories relative to that of the workspace. The root package is first.
    let mut open = vec![PathBuf::new()];
    for pattern in &workspace.members {
        open.extend(member_dirs(workspace_dir, pattern));
    }
    let mut seen = BTreeSet::new();
    while let Some(dir) = open.pop() {
        let manifest = workspace_dir.join(&dir).join("Cargo.toml");
        if !seen.insert(dir.clone()) || excluded.holds(&dir) || !manifest.is_file() {
            continue;
        }
        open.extend(path_dependency_dirs(&manifest, &dir, &inherited));
        selected.insert(manifest);
    }
}

/// `exclude` of a workspace. As in Cargo, an entry is a directory and no glob.
/// It holds for all that lies below it, but not for a directory that `members`
/// names in full.
struct Excluded {
    exclude: Vec<PathBuf>,
    named: Vec<PathBuf>,
}

impl Excluded {
    fn of(workspace: &WorkspaceSection) -> Self {
        let dirs = |entries: &[String]| {
            let dirs = entries.iter().map(Path::new).filter_map(normalize_inside);
            // The workspace directory itself is always part of the workspace.
            dirs.filter(|dir| dir.as_os_str() != "").collect()
        };
        Self {
            exclude: dirs(&workspace.exclude),
            named: dirs(&workspace.members),
        }
    }

    fn holds(&self, dir: &Path) -> bool {
        let below = |dirs: &[PathBuf]| dirs.iter().any(|above| dir.starts_with(above));
        below(&self.exclude) && !below(&self.named)
    }
}

/// `relative` without `.` and `..`, or `None` if it leaves the workspace
/// directory that it starts at.
fn normalize_inside(relative: &Path) -> Option<PathBuf> {
    let mut inside = PathBuf::new();
    for component in relative.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(name) => inside.push(name),
            Component::ParentDir if inside.pop() => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(inside)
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

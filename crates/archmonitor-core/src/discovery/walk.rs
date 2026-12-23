//! The walk of one source root.

use super::{path_excluded, relative_to};
use archmonitor_plugin_api::slash_path;
use globset::GlobSet;
use ignore::WalkBuilder;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Walk one root. Only `.gitignore` files take part, not a user's global ignore
/// file, so every machine checks the same files.
pub(super) fn walk_root(
    project_root: &Path,
    root: &Path,
    globs: &GlobSet,
    gitignore: bool,
) -> WalkBuilder {
    let globs = globs.clone();
    let in_repository = is_in_repository(root);
    let mut walker = WalkBuilder::new(walk_start(project_root, root));
    let (project_root, root) = (project_root.to_path_buf(), root.to_path_buf());
    walker
        .standard_filters(false)
        .git_ignore(gitignore)
        .parents(gitignore && in_repository)
        .require_git(in_repository)
        .filter_entry(move |entry| {
            let path = entry.path();
            if root.starts_with(path) {
                return true;
            }
            let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
            path.starts_with(&root)
                && !(is_git_dir(path)
                    || is_dir && path_excluded(&relative_to(&project_root, path), &globs))
        });
    walker
}

/// The note about a directory that the walk could not read. Its files stay
/// unchecked, so the report has to name it.
pub(super) fn unreadable_note(project_root: &Path, error: &ignore::Error) -> String {
    let reason = match error.io_error() {
        Some(error) => error.kind().to_string(),
        None => error.to_string(),
    };
    let Some(path) = error_path(error) else {
        return format!("could not read every directory: {reason}; some files were not checked");
    };
    let path = slash_path(&relative_to(project_root, path));
    format!("could not read {path}: {reason}; its files were not checked")
}

fn error_path(error: &ignore::Error) -> Option<&Path> {
    match error {
        ignore::Error::WithPath { path, .. } => Some(path),
        ignore::Error::WithDepth { err, .. } => error_path(err),
        _ => None,
    }
}

/// Where the walk of `root` starts. Like Git, it looks above the project only up
/// to the root of the repository. Without one, it starts at the project root to
/// see the `.gitignore` there, unless it would not reach the root from it.
pub(super) fn walk_start<'a>(project_root: &'a Path, root: &'a Path) -> &'a Path {
    let below_project = lexically_normal(root).starts_with(lexically_normal(project_root));
    if is_in_repository(root) || !below_project || is_behind_link(project_root, root) {
        root
    } else {
        project_root
    }
}

/// Whether `root`, or a directory between it and the project root, is a link. A
/// walk follows no link but the one that it starts at.
fn is_behind_link(project_root: &Path, root: &Path) -> bool {
    let below_project = |dir: &&Path| *dir != project_root && dir.starts_with(project_root);
    let mut directories = root.ancestors().take_while(below_project);
    directories.any(|dir| dir.is_symlink() && dir.is_dir())
}

/// Whether a repository holds `path`. For a link, that is the place it points to,
/// because the walk reads the `.gitignore` files above that place.
fn is_in_repository(path: &Path) -> bool {
    let resolved = fs::canonicalize(path).or_else(|_| std::path::absolute(path));
    let resolved = lexically_normal(&resolved.unwrap_or_else(|_| path.to_path_buf()));
    resolved.ancestors().any(|dir| dir.join(".git").exists())
}

/// `path` without its `..` parts. A root such as `app/../shared` only looks as if
/// it lay below `app`.
fn lexically_normal(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        let below_a_name = matches!(normal.components().next_back(), Some(Component::Normal(_)));
        match part {
            Component::CurDir => {}
            Component::ParentDir if below_a_name => {
                normal.pop();
            }
            part => normal.push(part),
        }
    }
    normal
}

fn is_git_dir(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str()) == Some(".git")
}

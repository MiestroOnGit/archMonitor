//! The walk of one source root.

use super::{path_excluded, relative_to};
use globset::GlobSet;
use ignore::WalkBuilder;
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
    // Like Git, look above the project only up to the root of the repository.
    // Without one, start at the project root to see its own `.gitignore`.
    let in_repository = is_in_repository(root);
    let below_project = lexically_normal(root).starts_with(lexically_normal(project_root));
    let start = if in_repository || !below_project {
        root
    } else {
        project_root
    };
    let (project_root, root) = (project_root.to_path_buf(), root.to_path_buf());
    let mut walker = WalkBuilder::new(start);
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

pub(super) fn is_in_repository(path: &Path) -> bool {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let path = lexically_normal(&path);
    path.ancestors().any(|dir| dir.join(".git").exists())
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

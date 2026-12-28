//! The walk of one source root.

use super::gitignore::Gitignores;
use super::{path_excluded, relative_to};
use archmonitor_plugin_api::slash_path;
use globset::GlobSet;
use ignore::WalkBuilder;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The directories that a walk did not enter because an exclude names them,
/// relative to the project root.
#[derive(Clone, Default)]
pub(super) struct Pruned(Arc<Mutex<BTreeSet<PathBuf>>>);

impl Pruned {
    /// The directories, sorted. Overlapping roots meet the same one twice.
    pub(super) fn take(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.lock()).into_iter().collect()
    }

    fn lock(&self) -> MutexGuard<'_, BTreeSet<PathBuf>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Walk one root. Only `.gitignore` files take part, not a user's global ignore
/// file, so every machine checks the same files. The walk does not enter a
/// directory that an exclude names, and puts it into `pruned`. One that
/// `.gitignore` names does not get that far.
pub(super) fn walk_root(
    project_root: &Path,
    root: &Path,
    globs: &GlobSet,
    gitignore: bool,
    pruned: &Pruned,
) -> WalkBuilder {
    let start = walk_start(project_root, root).to_path_buf();
    let mut walker = WalkBuilder::new(&start);
    // The `.gitignore` files above a link are those above the place it points to.
    let real_start = fs::canonicalize(&start).unwrap_or_else(|_| start.clone());
    let gitignores = gitignore.then(|| Gitignores::around(&real_start));
    let (project_root, root) = (project_root.to_path_buf(), root.to_path_buf());
    let (globs, pruned) = (globs.clone(), pruned.clone());
    // The library can skip what `.gitignore` names, but reads patterns in its own way.
    walker.standard_filters(false).filter_entry(move |entry| {
        let path = entry.path();
        let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
        let is_ignored = |files: &Gitignores| {
            let below_start = path.strip_prefix(&start);
            below_start.is_ok_and(|path| files.is_ignored(&real_start.join(path), is_dir))
        };
        if entry.depth() > 0 && gitignores.as_ref().is_some_and(is_ignored) {
            return false;
        }
        if root.starts_with(path) {
            return true;
        }
        if !path.starts_with(&root) || is_git_dir(path) {
            return false;
        }
        let relative = relative_to(&project_root, path);
        if is_dir && path_excluded(&relative, &globs) {
            pruned.lock().insert(relative);
            return false;
        }
        true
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

#[cfg(test)]
mod tests {
    use super::*;
    use globset::{Glob, GlobSetBuilder};
    use tempfile::TempDir;

    #[test]
    fn the_walk_stays_out_of_an_excluded_directory() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        for file in [
            "src/a.ts",
            "src/gen/deep/b.ts",
            "node_modules/pkg/lib/index.js",
            "ignored/pkg/c.ts",
        ] {
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), "").unwrap();
        }
        fs::write(root.join(".gitignore"), "ignored/\n").unwrap();
        let mut globs = GlobSetBuilder::new();
        for pattern in ["node_modules", "src/gen"] {
            globs.add(Glob::new(pattern).unwrap());
        }
        let pruned = Pruned::default();

        let walker = walk_root(root, root, &globs.build().unwrap(), true, &pruned);
        let mut met: Vec<String> = walker
            .build()
            .map(|entry| slash_path(&relative_to(root, entry.unwrap().path())))
            .collect();
        met.sort();

        // Nothing below `node_modules` and `src/gen` is read.
        assert_eq!(met, ["", ".gitignore", "src", "src/a.ts"]);
        // `.gitignore` hides `ignored` before an exclude gets to see it.
        let excluded = ["node_modules", "src/gen"].map(PathBuf::from);
        assert_eq!(pruned.take(), excluded);
    }
}

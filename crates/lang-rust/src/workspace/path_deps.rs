//! Path dependencies. Cargo makes those below a workspace directory members of
//! the workspace, whether `members` names them or not.

use super::normalize_inside;
use std::fs;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

/// The tables of a package, or of one of its targets, that hold dependencies.
const DEPENDENCY_TABLES: [&str; 5] = [
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "dev_dependencies",
    "build_dependencies",
];

/// `[workspace.dependencies]` of a workspace root. A member takes an entry of
/// it with `workspace = true`.
pub(super) struct Inherited {
    dependencies: Table,
}

impl Inherited {
    pub(super) fn read(workspace_manifest: &Path) -> Self {
        let manifest = read_table(workspace_manifest);
        let workspace = manifest.as_ref().and_then(|it| it.get("workspace"));
        let dependencies = workspace.and_then(|it| it.get("dependencies")?.as_table());
        Self {
            dependencies: dependencies.cloned().unwrap_or_default(),
        }
    }

    /// The directory of the path dependency `name`. Its path starts at the
    /// workspace directory.
    fn dir_of(&self, name: &str) -> Option<PathBuf> {
        let path = self.dependencies.get(name)?.get("path")?.as_str()?;
        normalize_inside(Path::new(path))
    }
}

/// Directories of the path dependencies of the package in `dir`, which holds
/// `manifest`. All are relative to the workspace directory. Those outside of
/// it are left out, because they are no members.
pub(super) fn path_dependency_dirs(
    manifest: &Path,
    dir: &Path,
    inherited: &Inherited,
) -> Vec<PathBuf> {
    let Some(manifest) = read_table(manifest) else {
        return Vec::new();
    };
    // `[target.'cfg(unix)'.dependencies]` holds dependencies, too.
    let targets = manifest.get("target").and_then(Value::as_table);
    let targets = targets.into_iter().flat_map(Table::values);
    let holders = targets.filter_map(Value::as_table).chain([&manifest]);
    let tables = holders.flat_map(|holder| DEPENDENCY_TABLES.iter().map(|key| holder.get(*key)));
    let dependencies = tables.flatten().filter_map(Value::as_table).flatten();
    dependencies
        .filter_map(|(name, dependency)| dependency_dir(name, dependency, dir, inherited))
        .collect()
}

fn dependency_dir(
    name: &str,
    dependency: &Value,
    dir: &Path,
    inherited: &Inherited,
) -> Option<PathBuf> {
    if let Some(path) = dependency.get("path").and_then(Value::as_str) {
        return normalize_inside(&dir.join(path));
    }
    let inherits = dependency.get("workspace").and_then(Value::as_bool);
    inherited.dir_of(name).filter(|_| inherits == Some(true))
}

fn read_table(manifest: &Path) -> Option<Table> {
    fs::read_to_string(manifest).ok()?.parse().ok()
}

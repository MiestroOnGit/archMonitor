use super::nested::excludes_path;
use super::{compile_globs, path_excluded};
use crate::config::{ConfigError, LoadedConfig};
use ignore::gitignore::Gitignore;
use std::path::{Path, PathBuf};

/// Whether a check would read a new source file at `path`, relative to the project
/// root. `config` has its nested configs.
pub(crate) fn covers(
    project_root: &Path,
    config: &LoadedConfig,
    path: &Path,
) -> Result<bool, ConfigError> {
    // Some of this compares text, so a doubled slash must not stay.
    let full: PathBuf = project_root.join(path).components().collect();
    let mut roots = config.raw.roots.iter();
    if !config.raw.roots.is_empty() && !roots.any(|it| full.starts_with(project_root.join(it))) {
        return Ok(false);
    }
    if path_excluded(path, &compile_globs(config)?) {
        return Ok(false);
    }
    for nested in &config.nested {
        if excludes_path(&nested.directory, &compile_globs(&nested.config)?, path) {
            return Ok(false);
        }
    }
    Ok(!config.raw.respect_gitignore || !is_ignored(project_root, &full))
}

/// Whether a `.gitignore` names a new file. The closest one that says something counts.
fn is_ignored(project_root: &Path, file: &Path) -> bool {
    // As the walk does, look above the project only in a repository.
    let mut above = file.ancestors();
    let repository = above.find(|directory| directory.join(".git").exists());
    let top = repository.unwrap_or(project_root);
    let directories = file.ancestors().skip(1);
    let directories = directories.take_while(|directory| directory.starts_with(top));
    let mut verdicts = directories.map(|directory| {
        let (rules, _) = Gitignore::new(directory.join(".gitignore"));
        rules.matched_path_or_any_parents(file, false).map(|_| ())
    });
    verdicts
        .find(|verdict| !verdict.is_none())
        .is_some_and(|verdict| verdict.is_ignore())
}

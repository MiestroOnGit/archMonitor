//! Configs in directories below the project root.

use super::{
    compile_globs, path_excluded, relative_to, walk_start, Candidate, ConfigSource, Place,
};
use crate::config::{config_in, load_nested_config, ConfigError, NestedConfig, CONFIG_FILES};
use globset::GlobSet;
use ignore::WalkBuilder;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Load every config below the root of `configs`, parents first. Files that one of them
/// excludes move from `candidates` to `skipped`.
pub(super) fn load_nested_configs(
    configs: &ConfigSource,
    globs: GlobSet,
    directories: BTreeSet<PathBuf>,
    candidates: &mut Vec<Candidate>,
    skipped: &mut Vec<PathBuf>,
) -> Result<Vec<NestedConfig>, ConfigError> {
    let mut excludes = vec![(PathBuf::new(), globs)];
    let mut found = Vec::new();
    for directory in directories {
        let Some((path, _)) = config_in(&configs.root.join(&directory)) else {
            continue;
        };
        let name = path.file_name().unwrap_or_default();
        let is_excluded = excludes
            .iter()
            .any(|(base, globs)| excludes_path(base, globs, &directory.join(name)));
        // `--config` can name a config below the project root.
        if is_excluded || is_same_file(&path, &configs.config.path) {
            continue;
        }
        let nested = load_nested_config(configs.root, &directory)?;
        let globs = compile_globs(&nested.config)?;
        for place in (configs.places)(&directory) {
            if !globs.is_empty() {
                skipped.extend(take_excluded(&place, &globs, candidates));
            }
            found.push(NestedConfig {
                directory: place.directory,
                files: place.files,
                config: nested.config.clone(),
            });
        }
        if !globs.is_empty() {
            excludes.push((directory, globs));
        }
    }
    Ok(found)
}

/// Take the files that `globs` of the config for `place` name out of `candidates`.
fn take_excluded(place: &Place, globs: &GlobSet, candidates: &mut Vec<Candidate>) -> Vec<PathBuf> {
    let (excluded, kept): (Vec<_>, Vec<_>) =
        std::mem::take(candidates).into_iter().partition(|file| {
            let files = place.files.as_ref();
            files.is_none_or(|files| files.contains(&file.relative))
                && excludes_path(&place.directory, globs, &file.relative)
        });
    *candidates = kept;
    excluded.into_iter().map(|file| file.relative).collect()
}

/// Directories below the project root that hold a config. Parents sort first.
pub(super) fn config_directories(
    project_root: &Path,
    roots: &[PathBuf],
    candidates: &[Candidate],
    shows_config: impl Fn(&Path) -> bool,
) -> BTreeSet<PathBuf> {
    let walked = candidates
        .iter()
        .filter(|file| file.relative.file_name().is_some_and(is_config_name))
        .filter_map(|file| file.relative.parent());
    // The walk does not see a config above the root it starts from.
    let above_roots = roots
        .iter()
        .filter_map(|root| root.strip_prefix(project_root).ok())
        .flat_map(|root| root.ancestors().skip(1))
        .filter(|directory| is_below_project_root(directory) && shows_config(directory));
    walked
        .chain(above_roots)
        .filter(|directory| is_below_project_root(directory))
        .map(Path::to_path_buf)
        .collect()
}

/// Whether a walk of `directory` finds a config in it. One that `.gitignore`
/// names stays out.
pub(super) fn shows_config(mut walker: WalkBuilder, project_root: &Path, directory: &Path) -> bool {
    // Outside a repository the walk starts at the project root.
    let start = walk_start(project_root, directory);
    let depth = relative_to(start, directory).components().count() + 1;
    let mut entries = walker.max_depth(Some(depth)).build().flatten();
    entries
        .any(|entry| entry.path().parent() == Some(directory) && is_config_name(entry.file_name()))
}

fn is_config_name(name: &OsStr) -> bool {
    CONFIG_FILES.iter().any(|(config, _)| name == *config)
}

/// Source roots can lie outside the project, as `../shared` does.
fn is_below_project_root(directory: &Path) -> bool {
    let mut parts = directory.components().peekable();
    parts.peek().is_some() && parts.all(|part| matches!(part, Component::Normal(_)))
}

pub(super) fn excludes_path(base: &Path, globs: &GlobSet, path: &Path) -> bool {
    path.strip_prefix(base)
        .is_ok_and(|inside| path_excluded(inside, globs))
}

fn is_same_file(left: &Path, right: &Path) -> bool {
    match (fs::canonicalize(left), fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

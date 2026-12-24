use super::nested::excludes_path;
use super::{compile_globs, path_excluded};
use crate::config::{ConfigError, LoadedConfig};
use std::path::Path;

/// Whether a check would read a new source file at `path`, relative to the project
/// root. `config` has its nested configs. This leaves `.gitignore` out.
pub(crate) fn covers(
    project_root: &Path,
    config: &LoadedConfig,
    path: &Path,
) -> Result<bool, ConfigError> {
    let full = project_root.join(path);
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
    Ok(true)
}

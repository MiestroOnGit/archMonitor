use crate::config::OverrideConfig;
use archmonitor_plugin_api::{slash_path, LanguageId};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::path::Path;

pub(crate) fn override_specificity(override_cfg: &OverrideConfig) -> u8 {
    match (
        !override_cfg.languages.is_empty(),
        !override_cfg.paths.is_empty(),
    ) {
        (true, true) => 3,
        (false, true) => 2,
        (true, false) => 1,
        (false, false) => 0,
    }
}

pub(crate) fn override_matches(
    override_cfg: &OverrideConfig,
    language: &LanguageId,
    path: &Path,
) -> bool {
    let language_ok = override_cfg.languages.is_empty()
        || override_cfg
            .languages
            .iter()
            .any(|item| item == language.as_str());
    if !language_ok {
        return false;
    }
    if override_cfg.paths.is_empty() {
        return true;
    }
    path_matches_any(path, &override_cfg.paths)
}

/// Whether an override path covers any of these files and packages.
pub(crate) fn any_path_matches<'a>(
    pattern: &str,
    mut paths: impl Iterator<Item = &'a Path>,
) -> bool {
    compile_path_globs(&[pattern.to_string()])
        .is_ok_and(|globs| paths.any(|path| glob_matches_path(&globs, &slash_path(path))))
}

fn path_matches_any(path: &Path, patterns: &[String]) -> bool {
    let Ok(globs) = compile_path_globs(patterns) else {
        return false;
    };
    let slash = slash_path(path);
    glob_matches_path(&globs, &slash)
}

fn compile_path_globs(patterns: &[String]) -> Result<GlobSet, globset::Error> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(&pattern.replace('\\', "/"))?);
        if !pattern.contains('*') && !pattern.contains('?') && !pattern.contains('[') {
            builder.add(Glob::new(&format!("{}/**", pattern.replace('\\', "/")))?);
        }
    }
    builder.build()
}

fn glob_matches_path(globs: &GlobSet, slash: &str) -> bool {
    if slash.is_empty() {
        return globs.is_match(".") || globs.is_match("");
    }
    if globs.is_match(slash) {
        return true;
    }
    // Directory packages should match `dir/**` even when the path is `dir`.
    if globs.is_match(format!("{slash}/__archmonitor__")) {
        return true;
    }
    let mut current = Path::new(slash);
    while let Some(parent) = current.parent() {
        let parent_slash = slash_path(parent);
        if parent_slash.is_empty() {
            break;
        }
        if globs.is_match(&parent_slash) {
            return true;
        }
        current = parent;
    }
    false
}

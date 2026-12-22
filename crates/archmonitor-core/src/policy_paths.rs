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

/// Which languages and paths each override covers, with the globs compiled.
#[derive(Debug)]
pub(crate) struct OverrideScopes(Vec<Scope>);

#[derive(Debug)]
struct Scope {
    languages: Vec<String>,
    /// `None` covers every path.
    paths: Option<GlobSet>,
}

impl OverrideScopes {
    pub(crate) fn new(overrides: &[OverrideConfig]) -> Self {
        Self(overrides.iter().map(Scope::new).collect())
    }

    /// Indexes of the overrides that cover a subject.
    pub(crate) fn matching(&self, language: &LanguageId, path: &Path) -> Vec<usize> {
        let slash = slash_path(path);
        self.0
            .iter()
            .enumerate()
            .filter(|(_, scope)| scope.covers(language, &slash))
            .map(|(index, _)| index)
            .collect()
    }
}

impl Scope {
    fn new(override_cfg: &OverrideConfig) -> Self {
        // Loading a config rejects globs that do not compile.
        let compile = || compile_path_globs(&override_cfg.paths).unwrap_or_default();
        Self {
            languages: override_cfg.languages.clone(),
            paths: (!override_cfg.paths.is_empty()).then(compile),
        }
    }

    fn covers(&self, language: &LanguageId, slash: &str) -> bool {
        let language_ok = self.languages.is_empty()
            || self.languages.iter().any(|item| item == language.as_str());
        language_ok
            && self
                .paths
                .as_ref()
                .is_none_or(|globs| glob_matches_path(globs, slash))
    }
}

/// Whether an override path covers any of these files and packages.
pub(crate) fn any_path_matches<'a>(
    pattern: &str,
    mut paths: impl Iterator<Item = &'a Path>,
) -> bool {
    compile_path_globs(&[pattern.to_string()])
        .is_ok_and(|globs| paths.any(|path| glob_matches_path(&globs, &slash_path(path))))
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

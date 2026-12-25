use crate::config::{FilesIn, LoadedConfig, OverrideConfig, RawConfig};
use crate::scope::relative_to;
use archmonitor_plugin_api::{slash_path, LanguageId};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::ops::Range;
use std::path::{Path, PathBuf};

fn override_specificity(override_cfg: &OverrideConfig) -> u8 {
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

/// The directory of a config, and the files in it that it is for.
type Scope = (PathBuf, FilesIn);

/// Everything that can replace a top-level setting of the root config, in the order
/// in which it applies: the overrides of the root config, then each nested config
/// with its own overrides, parents first.
#[derive(Debug, Default)]
pub(crate) struct Overrides {
    items: Vec<ScopedOverride>,
    /// The directory of each config, and which items come from it.
    configs: Vec<(Scope, Range<usize>)>,
}

#[derive(Debug)]
pub(crate) struct ScopedOverride {
    /// Directory of the config that this comes from.
    pub(crate) directory: PathBuf,
    pub(crate) settings: OverrideConfig,
    /// These are the top-level settings of a nested config, so its overrides
    /// inherit the severity.
    pub(crate) is_nested_config: bool,
    /// The compiled `paths`. `None` covers the whole directory.
    paths: Option<GlobSet>,
}

impl Overrides {
    pub(crate) fn new(config: &LoadedConfig) -> Self {
        let mut found = Self::default();
        let root = Path::new("");
        found.add(
            root,
            FilesIn::All,
            ScopedOverride::all_in(root, &config.raw),
        );
        for nested in &config.nested {
            let raw = &nested.config.raw;
            let settings = OverrideConfig {
                rules: raw.rules.clone(),
                severity: raw.severity,
                encapsulation: Some(raw.encapsulation.clone()),
                ..OverrideConfig::default()
            };
            let mut items = vec![ScopedOverride {
                is_nested_config: true,
                ..ScopedOverride::new(&nested.directory, settings)
            }];
            items.extend(ScopedOverride::all_in(&nested.directory, raw));
            found.add(&nested.directory, nested.files.clone(), items);
        }
        found
    }

    fn add(&mut self, directory: &Path, files: FilesIn, items: Vec<ScopedOverride>) {
        let start = self.items.len();
        self.items.extend(items);
        let range = start..self.items.len();
        self.configs.push(((directory.to_path_buf(), files), range));
    }

    /// Indexes of the overrides that cover a subject.
    pub(crate) fn matching(&self, language: &LanguageId, path: &Path) -> Vec<usize> {
        let mut found = Vec::new();
        for ((directory, files), range) in &self.configs {
            let is_left_out = !files.contain(path);
            if range.is_empty() || is_left_out || !path.starts_with(directory) {
                continue;
            }
            let slash = slash_path(&relative_to(directory, path));
            let covers = |index: &usize| {
                let item = &self.items[*index];
                !item.settings.except.contains(path) && item.covers(language, &slash)
            };
            found.extend(range.clone().filter(covers));
        }
        found
    }

    pub(crate) fn get(&self, index: usize) -> &ScopedOverride {
        &self.items[index]
    }
}

impl ScopedOverride {
    /// The overrides of one config, least specific first.
    fn all_in(directory: &Path, raw: &RawConfig) -> Vec<Self> {
        let mut settings: Vec<&OverrideConfig> = raw.overrides.iter().collect();
        settings.sort_by_key(|item| override_specificity(item));
        let settings = settings.into_iter().cloned();
        settings.map(|item| Self::new(directory, item)).collect()
    }

    fn new(directory: &Path, settings: OverrideConfig) -> Self {
        // Loading a config rejects globs that do not compile.
        let compile = || compile_path_globs(&settings.paths).unwrap_or_default();
        Self {
            directory: directory.to_path_buf(),
            paths: (!settings.paths.is_empty()).then(compile),
            settings,
            is_nested_config: false,
        }
    }

    /// Whether this covers a subject in its directory. `slash` is relative to it.
    fn covers(&self, language: &LanguageId, slash: &str) -> bool {
        let languages = &self.settings.languages;
        let language_ok =
            languages.is_empty() || languages.iter().any(|item| item == language.as_str());
        language_ok
            && self
                .paths
                .as_ref()
                .is_none_or(|globs| glob_matches_path(globs, slash))
    }
}

/// Whether an override path of the config in `directory` covers any of these files
/// and packages.
pub(crate) fn any_path_matches<'a>(
    directory: &Path,
    pattern: &str,
    paths: impl Iterator<Item = &'a Path>,
) -> bool {
    let mut paths = paths
        .filter(|path| path.starts_with(directory))
        .map(|path| slash_path(&relative_to(directory, path)));
    compile_path_globs(&[pattern.to_string()])
        .is_ok_and(|globs| paths.any(|path| glob_matches_path(&globs, &path)))
}

pub(crate) fn compile_path_globs(patterns: &[String]) -> Result<GlobSet, globset::Error> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(&pattern.replace('\\', "/"))?);
        if !pattern.contains('*') && !pattern.contains('?') && !pattern.contains('[') {
            builder.add(Glob::new(&format!("{}/**", pattern.replace('\\', "/")))?);
        }
    }
    builder.build()
}

pub(crate) fn glob_matches_path(globs: &GlobSet, slash: &str) -> bool {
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

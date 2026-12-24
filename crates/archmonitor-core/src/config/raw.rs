use super::baseline::{BaselineConfig, Growth};
use super::change_check::ChangeCheckConfig;
use super::overrides::OverrideConfig;
use super::rule::{EncapsulationConfig, RuleValue, Severity};
use super::{unique_keys, ConfigFormat};
use archmonitor_plugin_api::slash_path;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub roots: Vec<String>,
    #[serde(default)]
    pub severity: Option<Severity>,
    /// Without the key, the built-in excludes apply. An empty list turns them off.
    #[serde(default)]
    pub exclude: Option<Vec<String>>,
    #[serde(default)]
    pub exclude_from: Option<String>,
    /// Skip files that `.gitignore` names. On unless set to `false`.
    #[serde(default = "default_true")]
    pub respect_gitignore: bool,
    #[serde(default, deserialize_with = "unique_keys::deserialize")]
    pub rules: BTreeMap<String, RuleValue>,
    #[serde(default)]
    pub overrides: Vec<OverrideConfig>,
    #[serde(default)]
    pub encapsulation: EncapsulationConfig,
    #[serde(default)]
    pub baseline: Option<BaselineConfig>,
    #[serde(default)]
    pub change_check: Option<ChangeCheckConfig>,
}

impl RawConfig {
    pub fn baseline_growth(&self) -> Growth {
        let baseline = self.baseline.as_ref();
        baseline.and_then(|item| item.growth).unwrap_or_default()
    }
}

fn default_true() -> bool {
    true
}

fn default_version() -> u32 {
    1
}

impl Default for RawConfig {
    fn default() -> Self {
        Self {
            version: 1,
            roots: Vec::new(),
            severity: Some(Severity::Warn),
            exclude: None,
            exclude_from: None,
            respect_gitignore: true,
            rules: BTreeMap::new(),
            overrides: Vec::new(),
            encapsulation: EncapsulationConfig::default(),
            baseline: None,
            change_check: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct LoadedConfig {
    pub path: PathBuf,
    pub format: ConfigFormat,
    pub ignored_toml: Option<PathBuf>,
    pub raw: RawConfig,
    pub exclude_patterns: Vec<String>,
    /// Configs below the project root, parents first. Discovery finds them.
    pub nested: Vec<NestedConfig>,
}

/// A config below the project root. It applies to its own directory.
#[derive(Clone, Debug)]
pub struct NestedConfig {
    /// Relative to the project root.
    pub directory: PathBuf,
    pub config: LoadedConfig,
}

impl NestedConfig {
    /// The path of the config file, relative to the project root.
    pub(crate) fn relative_path(&self) -> String {
        let name = self.config.path.file_name().unwrap_or_default();
        slash_path(&self.directory.join(name))
    }
}

impl LoadedConfig {
    /// Whether both configs, with their nested ones, ask for the same.
    pub(crate) fn asks_the_same_as(&self, other: &Self) -> bool {
        let is_same = |left: &Self, right: &Self| {
            left.raw == right.raw && left.exclude_patterns == right.exclude_patterns
        };
        let mut nested = self.nested.iter().zip(&other.nested);
        is_same(self, other)
            && self.nested.len() == other.nested.len()
            && nested.all(|(left, right)| {
                left.directory == right.directory && is_same(&left.config, &right.config)
            })
    }

    /// Whether a rule is on for any part of the project.
    pub(crate) fn turns_on(&self, rule: &str) -> bool {
        let mut values = self.rule_maps().filter_map(|rules| rules.get(rule));
        values.any(|value| match value {
            RuleValue::Bool(on) => *on,
            RuleValue::Number(_) => true,
            RuleValue::Table(table) => table.severity != Some(Severity::Off),
        })
    }

    /// Every rule map of the project: top-level ones, and those of overrides.
    pub(crate) fn rule_maps(&self) -> impl Iterator<Item = &BTreeMap<String, RuleValue>> {
        let nested = self.nested.iter().map(|nested| &nested.config.raw);
        [&self.raw].into_iter().chain(nested).flat_map(|raw| {
            let overrides = raw.overrides.iter().map(|item| &item.rules);
            [&raw.rules].into_iter().chain(overrides)
        })
    }
}

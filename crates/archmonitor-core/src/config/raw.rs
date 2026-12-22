use super::overrides::OverrideConfig;
use super::rule::{EncapsulationConfig, RuleValue, Severity};
use super::{default_exclude_patterns, unique_keys, ConfigFormat};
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
    #[serde(default)]
    pub exclude: Vec<String>,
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
            exclude: default_exclude_patterns(),
            exclude_from: None,
            respect_gitignore: true,
            rules: BTreeMap::new(),
            overrides: Vec::new(),
            encapsulation: EncapsulationConfig::default(),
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
}

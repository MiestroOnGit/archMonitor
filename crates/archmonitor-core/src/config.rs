use globset::Glob;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("no archMonitor config found in {0}")]
    NotFound(PathBuf),
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid config {path}: {message}")]
    Parse { path: PathBuf, message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigFormat {
    Yaml,
    Toml,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    #[default]
    Warn,
    Off,
}

/// A rule entry may be a bare bool/number or a table with severity and params.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RuleValue {
    Bool(bool),
    Number(u64),
    Table(RuleTable),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RuleTable {
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub severity: Option<Severity>,
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub min: Option<u64>,
    #[serde(default)]
    pub max: Option<u64>,
    #[serde(default)]
    pub allow_static_nested: Option<bool>,
    #[serde(default)]
    pub layers: Vec<String>,
    #[serde(default)]
    pub may_depend_on: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub forbidden: Vec<ForbiddenDependency>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ForbiddenDependency {
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EncapsulationConfig {
    #[serde(default)]
    pub internal_names: Option<Vec<String>>,
    #[serde(default)]
    pub public_entries: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct OverrideConfig {
    pub languages: Vec<String>,
    pub paths: Vec<String>,
    pub rules: BTreeMap<String, RuleValue>,
    pub severity: Option<Severity>,
    pub encapsulation: Option<EncapsulationConfig>,
}

/// Accept `severity` either beside `rules` or nested inside the `rules` map, matching
/// the PLAN override example.
impl<'de> Deserialize<'de> for OverrideConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Helper {
            #[serde(default)]
            languages: Vec<String>,
            #[serde(default)]
            paths: Vec<String>,
            #[serde(default)]
            rules: BTreeMap<String, RuleMapValue>,
            #[serde(default)]
            severity: Option<Severity>,
            #[serde(default)]
            encapsulation: Option<EncapsulationConfig>,
        }

        #[derive(Deserialize)]
        #[serde(untagged)]
        enum RuleMapValue {
            Rule(RuleValue),
            Severity(Severity),
        }

        let helper = Helper::deserialize(deserializer)?;
        let mut rules = BTreeMap::new();
        let mut severity = helper.severity;
        for (key, value) in helper.rules {
            match value {
                RuleMapValue::Rule(rule) => {
                    rules.insert(key, rule);
                }
                RuleMapValue::Severity(found) if key == "severity" => {
                    if severity.is_none() {
                        severity = Some(found);
                    }
                }
                RuleMapValue::Severity(_) => {
                    return Err(serde::de::Error::custom(format!(
                        "rule '{key}' cannot be a severity string"
                    )));
                }
            }
        }
        Ok(Self {
            languages: helper.languages,
            paths: helper.paths,
            rules,
            severity,
            encapsulation: helper.encapsulation,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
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
    #[serde(default)]
    pub rules: BTreeMap<String, RuleValue>,
    #[serde(default)]
    pub overrides: Vec<OverrideConfig>,
    #[serde(default)]
    pub encapsulation: EncapsulationConfig,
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

pub fn default_exclude_patterns() -> Vec<String> {
    vec![
        "**/node_modules/**".into(),
        "**/target/**".into(),
        "**/build/**".into(),
        "**/dist/**".into(),
    ]
}

/// Discover `archmonitor.yaml`, then `.yml`, then `.toml`. YAML wins if both exist.
pub fn load_config(
    project_root: &Path,
    explicit: Option<&Path>,
) -> Result<LoadedConfig, ConfigError> {
    let (path, format, ignored_toml) = resolve_config_path(project_root, explicit)?;
    let text = fs::read_to_string(&path).map_err(|source| ConfigError::Io {
        path: path.clone(),
        source,
    })?;
    let mut raw = parse_raw(&path, format, &text)?;
    if raw.version != 1 {
        return Err(ConfigError::Parse {
            path: path.clone(),
            message: format!("unsupported config version {}", raw.version),
        });
    }
    if raw.severity.is_none() {
        raw.severity = Some(Severity::Warn);
    }
    let exclude_patterns = collect_exclude_patterns(project_root, &path, &raw)?;
    validate_globs(&path, &exclude_patterns)?;
    for override_cfg in &raw.overrides {
        validate_globs(&path, &override_cfg.paths)?;
    }
    Ok(LoadedConfig {
        path,
        format,
        ignored_toml,
        raw,
        exclude_patterns,
    })
}

fn resolve_config_path(
    project_root: &Path,
    explicit: Option<&Path>,
) -> Result<(PathBuf, ConfigFormat, Option<PathBuf>), ConfigError> {
    let toml_path = project_root.join("archmonitor.toml");
    let toml_exists = toml_path.is_file();

    if let Some(explicit) = explicit {
        let path = if explicit.is_absolute() {
            explicit.to_path_buf()
        } else {
            project_root.join(explicit)
        };
        if !path.is_file() {
            return Err(ConfigError::NotFound(path));
        }
        let format = format_from_path(&path);
        let ignored_toml = if format == ConfigFormat::Yaml && toml_exists {
            Some(toml_path)
        } else {
            None
        };
        return Ok((path, format, ignored_toml));
    }

    for name in ["archmonitor.yaml", "archmonitor.yml"] {
        let path = project_root.join(name);
        if path.is_file() {
            let ignored_toml = if toml_exists { Some(toml_path) } else { None };
            return Ok((path, ConfigFormat::Yaml, ignored_toml));
        }
    }
    if toml_exists {
        return Ok((toml_path, ConfigFormat::Toml, None));
    }
    Err(ConfigError::NotFound(project_root.to_path_buf()))
}

fn format_from_path(path: &Path) -> ConfigFormat {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("toml") => ConfigFormat::Toml,
        _ => ConfigFormat::Yaml,
    }
}

fn parse_raw(path: &Path, format: ConfigFormat, text: &str) -> Result<RawConfig, ConfigError> {
    match format {
        ConfigFormat::Yaml => serde_yaml_ng::from_str(text).map_err(|err| ConfigError::Parse {
            path: path.to_path_buf(),
            message: err.to_string(),
        }),
        ConfigFormat::Toml => toml::from_str(text).map_err(|err| ConfigError::Parse {
            path: path.to_path_buf(),
            message: err.to_string(),
        }),
    }
}

fn collect_exclude_patterns(
    project_root: &Path,
    config_path: &Path,
    raw: &RawConfig,
) -> Result<Vec<String>, ConfigError> {
    let mut patterns = if raw.exclude.is_empty() {
        default_exclude_patterns()
    } else {
        raw.exclude.clone()
    };
    if let Some(exclude_from) = &raw.exclude_from {
        let exclude_path = resolve_relative(project_root, config_path, exclude_from);
        let text = fs::read_to_string(&exclude_path).map_err(|source| ConfigError::Io {
            path: exclude_path.clone(),
            source,
        })?;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            patterns.push(trimmed.to_string());
        }
    }
    Ok(patterns)
}

fn resolve_relative(project_root: &Path, config_path: &Path, value: &str) -> PathBuf {
    let candidate = PathBuf::from(value);
    if candidate.is_absolute() {
        return candidate;
    }
    let beside_config = config_path
        .parent()
        .unwrap_or(project_root)
        .join(&candidate);
    if beside_config.is_file() {
        return beside_config;
    }
    project_root.join(candidate)
}

fn validate_globs(config_path: &Path, patterns: &[String]) -> Result<(), ConfigError> {
    for pattern in patterns {
        Glob::new(pattern).map_err(|err| ConfigError::Parse {
            path: config_path.to_path_buf(),
            message: format!("invalid glob '{pattern}': {err}"),
        })?;
    }
    Ok(())
}

pub const BUILTIN_RULE_IDS: &[&str] = &[
    "min_interface_implementations",
    "max_package_width",
    "max_package_depth",
    "max_injected_dependencies",
    "package_dependency_direction",
    "no_package_cycles",
    "max_package_fan_out",
    "no_internal_imports",
    "no_nested_types",
    "no_production_depends_on_test",
    "forbidden_dependencies",
    "max_types_per_package",
    "max_types_per_file",
    "max_lines_per_file",
    "max_function_lines",
    "max_nesting_depth",
    "max_cyclomatic_complexity",
];

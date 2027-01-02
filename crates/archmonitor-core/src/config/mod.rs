mod baseline;
mod builds;
pub use builds::BuildConfiguration;
mod change_check;
mod error;
mod normalize;
mod overrides;
mod raw;
mod rule;
mod schema;
mod scip;
pub(crate) use scip::IMPORT_RULES;
mod unique_keys;
mod validate;

use std::fs;
use std::path::{Path, PathBuf};

pub use baseline::{BaselineConfig, Growth};
pub use change_check::{ChangeCheckConfig, Response};
pub(crate) use error::config_in;
pub use error::{ConfigError, ConfigFormat, CONFIG_FILES};
pub use overrides::OverrideConfig;
pub use raw::{FilesIn, LoadedConfig, NestedConfig, RawConfig};
pub use rule::{
    EncapsulationConfig, ForbiddenDependency, ProtectedTarget, PublicApi, RuleTable, RuleValue,
    Severity,
};
pub use schema::{config_schema, SCHEMA_URL};
pub use scip::{ScipConfig, ScipMode, ScipNeeds};

/// The excludes of a config without `exclude`. `bin` is not among them: Cargo
/// and Node keep sources there.
pub fn default_exclude_patterns() -> Vec<String> {
    vec![
        "**/node_modules/**".into(),
        "**/target/**".into(),
        "**/build/**".into(),
        "**/dist/**".into(),
        "**/obj/**".into(),
        "**/.venv/**".into(),
        "**/venv/**".into(),
    ]
}

/// Discover `archmonitor.yaml`, then `.yml`, then `.toml`. YAML wins if both exist.
pub fn load_config(
    project_root: &Path,
    explicit: Option<&Path>,
) -> Result<LoadedConfig, ConfigError> {
    let file = resolve_config_path(project_root, explicit)?;
    let mut config = read_config(project_root, file, default_exclude_patterns())?;
    config.raw.severity.get_or_insert(Severity::Warn);
    Ok(config)
}

/// Load the config in `directory`, which is relative to the project root. Settings
/// that it leaves out stay unset, so they come from the configs above it.
pub(crate) fn load_nested_config(
    project_root: &Path,
    directory: &Path,
) -> Result<NestedConfig, ConfigError> {
    let absolute = project_root.join(directory);
    let file = resolve_config_path(&absolute, None)?;
    Ok(NestedConfig {
        directory: directory.to_path_buf(),
        files: FilesIn::All,
        config: read_config(&absolute, file, Vec::new())?,
    })
}

/// A config file, its format, and the TOML config that it hides.
type ConfigFile = (PathBuf, ConfigFormat, Option<PathBuf>);

/// `default_exclude` applies to a config without `exclude`.
fn read_config(
    directory: &Path,
    (path, format, ignored_toml): ConfigFile,
    default_exclude: Vec<String>,
) -> Result<LoadedConfig, ConfigError> {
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
    let mut exclude_patterns = collect_exclude_patterns(directory, &path, &raw, default_exclude)?;
    normalize::normalize_patterns(&mut exclude_patterns);
    normalize::normalize(&mut raw);
    validate::validate(&raw, &exclude_patterns).map_err(|message| ConfigError::Parse {
        path: path.clone(),
        message,
    })?;
    Ok(LoadedConfig {
        path,
        format,
        ignored_toml,
        raw,
        exclude_patterns,
        nested: Vec::new(),
    })
}

/// Find the nearest directory at or above `start` that holds a config, and that
/// config. The search stops at the root of the Git repository.
pub fn find_project_root(start: &Path) -> Result<(PathBuf, PathBuf), ConfigError> {
    for dir in start.ancestors() {
        if let Some((config, _)) = config_in(dir) {
            return Ok((dir.to_path_buf(), config));
        }
        if dir.join(".git").exists() {
            break;
        }
    }
    Err(ConfigError::NotFound(start.to_path_buf()))
}

fn resolve_config_path(
    project_root: &Path,
    explicit: Option<&Path>,
) -> Result<ConfigFile, ConfigError> {
    let toml_path = project_root.join("archmonitor.toml");
    let toml_exists = toml_path.is_file();

    if let Some(explicit) = explicit {
        return resolve_explicit_config(project_root, explicit);
    }

    if let Some((path, format)) = config_in(project_root) {
        let ignored_toml = (format == ConfigFormat::Yaml && toml_exists).then_some(toml_path);
        return Ok((path, format, ignored_toml));
    }
    Err(ConfigError::NotFound(project_root.to_path_buf()))
}

fn resolve_explicit_config(
    project_root: &Path,
    explicit: &Path,
) -> Result<ConfigFile, ConfigError> {
    let path = if explicit.is_absolute() {
        explicit.to_path_buf()
    } else {
        project_root.join(explicit)
    };
    if !path.is_file() {
        return Err(ConfigError::NotFound(path));
    }
    let format = format_from_path(&path);
    // Naming a config is a choice, so another one beside it needs no note.
    Ok((path, format, None))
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
    let parsed = match format {
        ConfigFormat::Yaml => parse_yaml(text),
        ConfigFormat::Toml => parse_toml(text),
    };
    parsed.map_err(|message| ConfigError::Parse {
        path: path.to_path_buf(),
        message,
    })
}

fn parse_yaml(text: &str) -> Result<RawConfig, String> {
    let raw = serde_yaml_ng::from_str(text).map_err(|err| err.to_string())?;
    let value = serde_yaml_ng::from_str(text).map_err(|err| err.to_string())?;
    check_shapes(value)?;
    Ok(raw)
}

fn parse_toml(text: &str) -> Result<RawConfig, String> {
    let raw = toml::from_str(text).map_err(|err| err.to_string())?;
    let value: toml::Value = toml::from_str(text).map_err(|err| err.to_string())?;
    check_shapes(serde_yaml_ng::to_value(value).map_err(|err| err.to_string())?)?;
    Ok(raw)
}

/// Each parser is lenient in its own way: YAML reads `roots: [7]` as a string, and
/// TOML fills a table from `["a", "b"]`. Reading the plain data once more, without
/// the parser, makes both formats accept the same configs.
fn check_shapes(mut value: serde_yaml_ng::Value) -> Result<(), String> {
    if value.is_null() {
        return Ok(());
    }
    drop_empty_settings(&mut value);
    let checked = serde_yaml_ng::from_value::<RawConfig>(value);
    checked.map(|_| ()).map_err(|err| {
        let mut message = err.to_string();
        if message.ends_with("expected a string") {
            message.push_str("; put it in quotes");
        }
        message
    })
}

/// A YAML key whose entries are all commented out counts as not set, wherever the
/// first reading allowed it.
fn drop_empty_settings(value: &mut serde_yaml_ng::Value) {
    match value {
        serde_yaml_ng::Value::Mapping(settings) => {
            settings.retain(|_, item| !item.is_null());
            settings.values_mut().for_each(drop_empty_settings);
        }
        serde_yaml_ng::Value::Sequence(items) => items.iter_mut().for_each(drop_empty_settings),
        _ => {}
    }
}

fn collect_exclude_patterns(
    project_root: &Path,
    config_path: &Path,
    raw: &RawConfig,
    default_exclude: Vec<String>,
) -> Result<Vec<String>, ConfigError> {
    // An empty list is a choice, so only a config without the key gets the defaults.
    let mut patterns = raw.exclude.clone().unwrap_or(default_exclude);
    if let Some(exclude_from) = &raw.exclude_from {
        append_exclude_file(project_root, config_path, exclude_from, &mut patterns)?;
    }
    Ok(patterns)
}

fn append_exclude_file(
    project_root: &Path,
    config_path: &Path,
    exclude_from: &str,
    patterns: &mut Vec<String>,
) -> Result<(), ConfigError> {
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
    Ok(())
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

/// Rules whose findings are wrong too often to fail a check. They warn at most,
/// and `--fail-on warn` leaves them out.
pub(crate) const WARN_ONLY_RULE_IDS: &[&str] = &["weakened_tests", "missed_edits"];

/// Rules about what a change does. They need `check --base`.
pub(crate) const CHANGE_RULE_IDS: &[&str] = &["weakened_tests", "missed_edits"];

pub const BUILTIN_RULE_IDS: &[&str] = &[
    "min_interface_implementations",
    "max_package_width",
    "max_package_depth",
    "max_injected_dependencies",
    "package_dependency_direction",
    "no_file_cycles",
    "max_package_fan_in",
    "no_unresolved_project_imports",
    "independent_packages",
    "no_private_header_leaks",
    "no_go_blank_imports",
    "max_go_exported_types",
    "go_package_contents",
    "no_go_private_results",
    "no_base_uses_derived",
    "no_type_cycles",
    "go_interface_ownership",
    "no_package_cycles",
    "namespace_matches_folders",
    "max_package_fan_out",
    "no_internal_imports",
    "no_nested_types",
    "no_production_depends_on_test",
    "no_undeclared_dependencies",
    "no_relative_package_imports",
    "no_private_python_imports",
    "no_duplicate_rust_loads",
    "no_unreachable_files",
    "weakened_tests",
    "missed_edits",
    "protected_dependencies",
    "forbidden_dependencies",
    "no_duplicate_code",
    "no_unused_code",
    "max_types_per_package",
    "max_types_per_file",
    "max_lines_per_file",
    "max_function_lines",
    "max_nesting_depth",
    "max_cyclomatic_complexity",
];

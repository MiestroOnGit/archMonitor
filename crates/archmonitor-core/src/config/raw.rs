use super::baseline::{BaselineConfig, Growth};
use super::change_check::ChangeCheckConfig;
use super::overrides::OverrideConfig;
use super::rule::{EncapsulationConfig, RuleValue, Severity};
use super::scip::ScipConfig;
use super::{unique_keys, ConfigFormat};
use archmonitor_plugin_api::slash_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Other names of a path, a pattern, or a package.
type Names<'a> = dyn Fn(&str) -> Option<Vec<String>> + 'a;

/// Settings whose values are no paths, patterns, or packages.
const NO_NAMES: &[&str] = &[
    "languages",
    "severity",
    "external",
    "encapsulation",
    "exclude_from",
    "baseline",
    "change_check",
    "scip",
    "entry_points",
];

/// Settings that are a table with a package as each key.
const BY_PACKAGE: &[&str] = &["may_depend_on"];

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
    #[serde(default)]
    pub scip: Option<ScipConfig>,
}

impl RawConfig {
    /// Replace each path, pattern, and package that `names` has other names for. A list
    /// gets all of them.
    pub(crate) fn map_names(&mut self, names: &Names) {
        let mapped = serde_json::to_value(&*self).map(|value| map_names(value, names));
        if let Ok(mapped) = mapped.and_then(serde_json::from_value) {
            *self = mapped;
        }
    }

    pub fn baseline_growth(&self) -> Growth {
        let baseline = self.baseline.as_ref();
        baseline.and_then(|item| item.growth).unwrap_or_default()
    }
}

fn map_names(value: Value, names: &Names) -> Value {
    match value {
        Value::String(text) => {
            let first = names(&text).and_then(|names| names.into_iter().next());
            Value::String(first.unwrap_or(text))
        }
        Value::Array(items) => {
            let mapped = items.into_iter().flat_map(|item| map_item(item, names));
            Value::Array(mapped.collect())
        }
        Value::Object(fields) => {
            let fields = fields.into_iter();
            // An unset field reads the same as one that is left out.
            let fields = fields.filter(|(_, value)| !value.is_null());
            let mapped = fields.map(|(name, value)| {
                let value = match &*name {
                    name if NO_NAMES.contains(&name) => value,
                    name if BY_PACKAGE.contains(&name) => map_keys(value, names),
                    _ => map_names(value, names),
                };
                (name, value)
            });
            Value::Object(mapped.collect())
        }
        other => other,
    }
}

/// An item of a list becomes one for each of its names. A pair such as `from` and `to`
/// becomes one for each way to name both.
fn map_item(item: Value, names: &Names) -> Vec<Value> {
    let mut fields = match item {
        Value::String(text) => {
            let names = names(&text).unwrap_or_else(|| vec![text]);
            return names.into_iter().map(Value::String).collect();
        }
        Value::Object(fields) => fields,
        other => return vec![map_names(other, names)],
    };
    let mut single = Vec::new();
    for (field, value) in &fields {
        let text = value
            .as_str()
            .filter(|_| !NO_NAMES.contains(&field.as_str()));
        single.extend(text.and_then(names).map(|names| (field.clone(), names)));
    }
    fields.retain(|field, _| !single.iter().any(|(name, _)| name == field));
    let mut items = vec![map_names(Value::Object(fields), names)];
    for (field, names) in single {
        let named = |item: &Value, name: &String| {
            let mut item = item.clone();
            item[&field] = Value::String(name.clone());
            item
        };
        let with_each = items
            .iter()
            .flat_map(|item| names.iter().map(|name| named(item, name)));
        items = with_each.collect();
    }
    items
}

fn map_keys(value: Value, names: &Names) -> Value {
    let Value::Object(fields) = value else {
        return value;
    };
    let mapped = fields.into_iter().flat_map(|(name, value)| {
        let value = map_names(value, names);
        let names = names(&name).unwrap_or_else(|| vec![name]);
        names.into_iter().map(move |name| (name, value.clone()))
    });
    Value::Object(mapped.collect())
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
            scip: None,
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
    /// Which files in it, because a change can move some in or out.
    pub files: FilesIn,
    pub config: LoadedConfig,
}

/// The files in a directory that a config is for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FilesIn {
    #[default]
    All,
    Only(BTreeSet<PathBuf>),
    AllBut(BTreeSet<PathBuf>),
}

impl FilesIn {
    pub(crate) fn contain(&self, file: &Path) -> bool {
        match self {
            Self::All => true,
            Self::Only(files) => files.contains(file),
            Self::AllBut(files) => !files.contains(file),
        }
    }
}

impl NestedConfig {
    /// The path of the config file, relative to the project root.
    pub(crate) fn relative_path(&self) -> String {
        let name = self.config.path.file_name().unwrap_or_default();
        slash_path(&self.directory.join(name))
    }
}

impl LoadedConfig {
    /// Write the source roots below `project_root` without it. A config can name them by
    /// full paths, which would lead another version of the code back here.
    pub fn make_roots_relative(&mut self, project_root: &Path) {
        for root in &mut self.raw.roots {
            match path_inside(Path::new(root.as_str()), project_root) {
                Some(inside) if inside.is_empty() => *root = ".".into(),
                Some(inside) => *root = inside,
                None => {}
            }
        }
    }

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
        values.any(RuleValue::turns_on)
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

/// The rest of a full path that leads into `directory`.
fn path_inside(path: &Path, directory: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    if let Ok(inside) = path.strip_prefix(directory) {
        return Some(slash_path(inside));
    }
    let (path, directory) = (path.canonicalize().ok()?, directory.canonicalize().ok()?);
    path.strip_prefix(directory).ok().map(slash_path)
}

#[cfg(test)]
mod tests {
    use super::RawConfig;

    #[test]
    fn a_config_stays_the_same_but_for_the_names() {
        let config = r#"{
            "version": 1, "roots": ["src"], "severity": "error", "exclude": ["src/gen/**"],
            "respect_gitignore": false,
            "rules": {
                "no_package_cycles": true,
                "max_lines_per_file": 300,
                "max_function_lines": {"max": 10, "exclude": ["src/a.py"], "severity": "warn"},
                "package_dependency_direction": {"layers": ["src/api", "domain"]},
                "forbidden_dependencies": {"forbidden": [{"from": "src/api", "to": "src/web"}]}
            },
            "overrides": [{"paths": ["src/old/**"], "rules": {"max_function_lines": 50}}],
            "encapsulation": {"public_entries": {"python": ["__init__.py"]}},
            "baseline": {"growth": "any"},
            "change_check": {"loosened_rules": "report"}
        }"#;
        let read = |text: &str| serde_json::from_str::<RawConfig>(text).unwrap();
        let mut mapped = read(config);
        mapped.map_names(&|_| None);
        assert_eq!(mapped, read(config));
        mapped.map_names(&|name| {
            let inside = name.strip_prefix("src")?;
            Some(vec![format!("lib{inside}")])
        });
        assert_eq!(mapped, read(&config.replace("src", "lib")));
    }

    #[test]
    fn only_paths_and_packages_get_other_names() {
        let read = |text: &str| serde_json::from_str::<RawConfig>(text).unwrap();
        let config = r#"{
            "rules": {"package_dependency_direction": {"may_depend_on": {"python": ["python/db"]}}},
            "overrides": [{"languages": ["python"], "paths": ["python"]}]
        }"#;
        let renamed = |name: &str| {
            let inside = name.strip_prefix("python")?;
            Some(vec![format!("py{inside}")])
        };
        let mut mapped = read(config);
        mapped.map_names(&renamed);
        let expected = config
            .replace("python", "py")
            .replace("[\"py\"], \"paths", "[\"python\"], \"paths");
        assert_eq!(mapped, read(&expected));
    }

    #[test]
    fn a_pair_gets_each_combination_of_its_names() {
        let read = |text: &str| serde_json::from_str::<RawConfig>(text).unwrap();
        let config = |pairs: &str| {
            read(&format!(
                r#"{{"rules": {{"forbidden_dependencies": {{"forbidden": [{pairs}]}}}}}}"#
            ))
        };
        let mut mapped = config(r#"{"from": "a", "to": "b"}"#);
        mapped.map_names(&|name| Some(vec![format!("old/{name}"), name.to_string()]));
        let expected = config(
            r#"{"from": "old/a", "to": "old/b"}, {"from": "old/a", "to": "b"},
               {"from": "a", "to": "old/b"}, {"from": "a", "to": "b"}"#,
        );
        assert_eq!(mapped, expected);
    }
}

//! The schema and the loader accept the same configs.

#[path = "common/schema_check.rs"]
mod schema_check;
#[path = "common/schema_example.rs"]
mod schema_example;

use archmonitor_core::{
    config_schema, init_project, load_config, ConfigFormat, InitOptions, RawConfig,
    BUILTIN_RULE_IDS,
};
use schema_check::is_valid;
use schema_example::{example_config, EXCLUDE_FILE, VARIANTS};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs;
use tempfile::TempDir;

fn schema() -> Value {
    serde_json::from_str(&config_schema()).unwrap()
}

/// Loads configs from one directory, which holds the files they may name.
struct Loader(TempDir);

impl Loader {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        for name in [EXCLUDE_FILE, "text"] {
            fs::write(dir.path().join(name), "legacy/**\n").unwrap();
        }
        Self(dir)
    }

    fn load(&self, config: &Value) -> Result<RawConfig, String> {
        let path = self.0.path().join("archmonitor.yaml");
        // People leave a key empty rather than writing `null`.
        let text = serde_yaml_ng::to_string(config).unwrap();
        let text = text.replace(": null\n", ":\n");
        fs::write(path, text.trim_start_matches("null\n")).unwrap();
        let loaded = load_config(self.0.path(), None);
        loaded
            .map(|config| config.raw)
            .map_err(|err| err.to_string())
    }
}

#[test]
fn schema_accepts_the_configs_that_exist() {
    let schema = schema();
    for variant in 0..VARIANTS {
        assert!(is_valid(&schema, &example_config(variant)), "{variant}");
    }

    let own = include_str!("../../../archmonitor.yaml");
    let own: Value = serde_yaml_ng::from_str(own).unwrap();
    assert!(is_valid(&schema, &own));

    for format in [ConfigFormat::Yaml, ConfigFormat::Toml] {
        let dir = TempDir::new().unwrap();
        init_project(&InitOptions {
            project_root: dir.path().to_path_buf(),
            add_hooks: false,
            format,
        })
        .unwrap();
        let text = fs::read_to_string(dir.path().join(format.file_name())).unwrap();
        let config: Value = match format {
            ConfigFormat::Yaml => serde_yaml_ng::from_str(&text).unwrap(),
            ConfigFormat::Toml => toml::from_str(&text).unwrap(),
        };
        assert!(is_valid(&schema, &config), "{format:?}");
    }
}

/// Put a value of every other kind in every place of a config.
#[test]
fn schema_and_loader_agree_on_every_value() {
    let (schema, loader) = (schema(), Loader::new());
    let replacements = [
        json!(null),
        json!(true),
        json!(7),
        json!(-1),
        json!(1_000_000),
        json!("text"),
        json!([]),
        json!([7]),
        json!({}),
        json!({ "unknown": 1 }),
    ];
    let mut differences = Vec::new();
    for example in small_examples() {
        let mut pointers = Vec::new();
        collect_pointers(&example, String::new(), &mut pointers);
        for (pointer, replacement) in pairs(&pointers, &replacements) {
            let mut config = example.clone();
            *config.pointer_mut(pointer).unwrap() = replacement.clone();
            let (valid, loaded) = (is_valid(&schema, &config), loader.load(&config));
            if valid != loaded.is_ok() {
                differences.push(format!("{config}: schema {valid}, {loaded:.90?}"));
            }
        }
    }
    assert!(differences.is_empty(), "{differences:#?}");
}

fn pairs<'a, A, B>(left: &'a [A], right: &'a [B]) -> impl Iterator<Item = (&'a A, &'a B)> {
    left.iter()
        .flat_map(move |one| right.iter().map(move |other| (one, other)))
}

/// The full example in parts: one config for each setting and each rule.
fn small_examples() -> Vec<Value> {
    let entries = |value: &Value| {
        let entries = value.as_object().unwrap().clone().into_iter();
        entries.map(|(key, value)| json!({ key: value }))
    };
    let settings = |value: &Value| -> Vec<Value> {
        let settings = entries(value);
        settings
            .flat_map(|setting| match setting.get("rules") {
                Some(rules) => entries(rules)
                    .map(|rule| json!({ "rules": rule }))
                    .collect(),
                None => vec![setting],
            })
            .collect()
    };
    let example = example_config(VARIANTS - 1);
    let overrides = settings(&example["overrides"][0]).into_iter();
    settings(&example)
        .into_iter()
        .filter(|setting| setting.get("overrides").is_none())
        .chain(overrides.map(|setting| json!({ "overrides": [setting] })))
        .collect()
}

fn collect_pointers(value: &Value, pointer: String, found: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            for (key, item) in object {
                let key = key.replace('~', "~0").replace('/', "~1");
                collect_pointers(item, format!("{pointer}/{key}"), found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                collect_pointers(item, format!("{pointer}/{index}"), found);
            }
        }
        _ => {}
    }
    found.push(pointer);
}

#[test]
fn schema_and_loader_agree_on_the_settings_of_each_rule() {
    let (schema, loader) = (schema(), Loader::new());
    let example = example_config(VARIANTS - 1);
    let mut samples = Map::new();
    for rule in example["rules"].as_object().unwrap().values() {
        samples.extend(rule.as_object().unwrap().clone());
    }
    for id in BUILTIN_RULE_IDS {
        for (setting, value) in &samples {
            let config = json!({ "rules": { (*id): { setting: value } } });
            let (valid, loaded) = (is_valid(&schema, &config), loader.load(&config));
            assert_eq!(valid, loaded.is_ok(), "{id}.{setting}: {loaded:?}");
            let manifest = json!({"build_rules": {(*id):{setting:value}}});
            let supported = is_valid(&schema, &manifest);
            assert_eq!(
                supported,
                loader.load(&manifest).is_ok(),
                "build_rules.{id}.{setting}"
            );
        }
        for setting in ["enabled", "severity", "exclude"] {
            assert!(
                example["rules"][id][setting] != Value::Null,
                "{id}.{setting}"
            );
        }
    }
}

/// The checks above start from examples that the schema provides, so they cannot
/// see a setting that it lacks.
#[test]
fn schema_has_every_setting_the_loader_knows() {
    let example = example_config(VARIANTS - 1);
    let loaded = Loader::new().load(&example).unwrap();
    let known = setting_paths(&serde_json::to_value(&loaded).unwrap());
    let mut described = setting_paths(&example);
    // The loader moves this one to `overrides[].severity`.
    assert!(described.remove("overrides.rules.severity"));
    assert_eq!(known, described);
}

/// Settings with the place they belong to. Rules share one set of settings, and
/// names that a project chooses do not matter.
fn setting_paths(config: &Value) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    collect_paths(config, "", &mut found);
    found
}

fn collect_paths(value: &Value, path: &str, found: &mut BTreeSet<String>) {
    match value {
        Value::Object(object) => {
            for (key, item) in object {
                // Both collections use RuleTable. Their allowed fields are
                // checked individually in the test above.
                let path = if path == "build_rules" { "rules" } else { path };
                let is_rule = BUILTIN_RULE_IDS.contains(&key.as_str());
                let key = if is_rule { "<rule>" } else { key };
                let path = format!("{path}.{key}").trim_start_matches('.').to_string();
                collect_paths(item, &path, found);
                found.insert(path);
            }
        }
        Value::Array(items) => items
            .iter()
            .for_each(|item| collect_paths(item, path, found)),
        _ => {}
    }
}

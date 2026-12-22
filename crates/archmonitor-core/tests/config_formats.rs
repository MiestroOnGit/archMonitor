//! Every config format supports every setting and treats it the same way.

#[path = "common/schema_example.rs"]
mod schema_example;

use archmonitor_core::{load_config, ConfigFormat, LoadedConfig, CONFIG_FILES};
use schema_example::{example_config, EXCLUDE_FILE, VARIANTS};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use tempfile::TempDir;

fn write_as(format: ConfigFormat, config: &Value) -> String {
    match format {
        ConfigFormat::Yaml => serde_yaml_ng::to_string(config).unwrap(),
        ConfigFormat::Toml => toml::to_string(config).unwrap(),
    }
}

/// Load `config` from a file called `name`. Errors lose what only one parser
/// adds: the file name, the position, and the excerpt.
fn load_as(name: &str, format: ConfigFormat, config: &Value) -> Result<LoadedConfig, String> {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join(name);
    fs::write(&path, write_as(format, config)).unwrap();
    fs::write(dir.path().join(EXCLUDE_FILE), "legacy/**\n").unwrap();
    load_config(dir.path(), None).map_err(|error| {
        let message = error.to_string();
        let prefix = format!("invalid config {}: ", path.display());
        let message = message.strip_prefix(&prefix).unwrap_or(&message);
        match format {
            ConfigFormat::Yaml => message.split(" at line ").next().unwrap().to_string(),
            ConfigFormat::Toml => message.trim_end().lines().last().unwrap().to_string(),
        }
    })
}

#[test]
fn every_format_loads_every_setting_alike() {
    for variant in 0..VARIANTS {
        let config = example_config(variant);
        let mut first: Option<LoadedConfig> = None;
        for (name, format) in CONFIG_FILES {
            let loaded = load_as(name, *format, &config)
                .unwrap_or_else(|error| panic!("{name}, variant {variant}: {error}\n{config:#}"));
            assert_eq!(loaded.format, *format);
            let expected = first.get_or_insert_with(|| loaded.clone());
            assert_eq!(loaded.raw, expected.raw, "{name}");
            assert_eq!(loaded.exclude_patterns, expected.exclude_patterns, "{name}");
        }
    }
}

/// The examples come from the schema, so a setting that it lacks would go
/// untested.
#[test]
fn schema_has_every_setting_the_loader_knows() {
    let config = example_config(VARIANTS - 1);
    let (name, format) = CONFIG_FILES[0];
    let loaded = load_as(name, format, &config).unwrap();
    let known = keys(&serde_json::to_value(&loaded.raw).unwrap());
    assert_eq!(known, keys(&config));
}

fn keys(value: &Value) -> BTreeSet<String> {
    match value {
        Value::Object(object) => object
            .iter()
            .flat_map(|(key, value)| keys(value).into_iter().chain([key.clone()]))
            .collect(),
        Value::Array(items) => items.iter().flat_map(keys).collect(),
        _ => BTreeSet::new(),
    }
}

#[test]
fn every_format_rejects_the_same_mistakes_alike() {
    let mistakes = [
        json!({ "version": 2 }),
        json!({ "root": ["src"] }),
        json!({ "roots": "src" }),
        json!({ "roots": [7] }),
        json!({ "exclude": [true] }),
        json!({ "severity": "loud" }),
        json!({ "respect_gitignore": "no" }),
        json!({ "exclude": ["src/{a"] }),
        json!({ "rules": { "no_package_cycle": true } }),
        json!({ "rules": { "no_package_cycles": 3 } }),
        json!({ "rules": { "no_package_cycles": "error" } }),
        json!({ "rules": { "max_package_width": -1 } }),
        json!({ "rules": { "max_package_width": 1.5 } }),
        json!({ "rules": { "max_package_width": { "maximum": 1 } } }),
        json!({ "rules": { "max_package_width": { "min": 1 } } }),
        json!({ "rules": { "max_package_width": { "severity": "loud" } } }),
        json!({ "rules": { "no_production_depends_on_test": { "test_paths": [] } } }),
        json!({ "rules": { "forbidden_dependencies": { "forbidden": [{ "from": "a" }] } } }),
        json!({ "rules": { "forbidden_dependencies": { "forbidden": [{ "to": "a" }] } } }),
        json!({ "overrides": [{ "language": ["java"] }] }),
        json!({ "overrides": [{ "paths": ["["] }] }),
        json!({ "overrides": [{ "rules": { "max_package_width": "error" } }] }),
        json!({ "encapsulation": { "internal": ["impl"] } }),
        json!({ "encapsulation": [["impl"]] }),
        json!({ "overrides": [[["java"], ["src"]]] }),
        json!({ "severity": { "error": {} } }),
        json!({ "rules": { "forbidden_dependencies": { "forbidden": [["a", "b"]] } } }),
    ];
    for config in mistakes {
        let errors: Vec<String> = CONFIG_FILES
            .iter()
            .map(|(name, format)| {
                load_as(name, *format, &config)
                    .err()
                    .unwrap_or_else(|| panic!("{name} accepts {config}"))
            })
            .collect();
        for error in &errors {
            // YAML also names the setting in front of the reason, and says that
            // text such as `7` or `yes` needs quotes.
            let yaml = errors[0].trim_end_matches("; put it in quotes");
            assert!(
                yaml.ends_with(error.trim_end_matches("; put it in quotes")),
                "{errors:#?}"
            );
        }
    }
}

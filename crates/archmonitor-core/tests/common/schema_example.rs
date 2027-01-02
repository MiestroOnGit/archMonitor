//! Example configs built from the config schema, so a new setting is part of
//! them without a change here.

use archmonitor_core::config_schema;
use serde_json::{Map, Value};

/// Enough variants to use every form of a rule: boolean, number, and table.
pub const VARIANTS: usize = 3;

/// The exclude file that every example names.
pub const EXCLUDE_FILE: &str = "more.exclude";

/// A config that sets every property of the schema.
pub fn example_config(variant: usize) -> Value {
    let schema: Value = serde_json::from_str(&config_schema()).unwrap();
    let mut config = example(&schema, &schema, variant);
    config["exclude_from"] = EXCLUDE_FILE.into();
    config
}

fn example(schema: &Value, root: &Value, variant: usize) -> Value {
    let pick = |options: &Value| {
        let options = options.as_array().unwrap();
        // TOML has no null.
        let options: Vec<&Value> = options.iter().filter(|item| !item.is_null()).collect();
        options[variant.min(options.len() - 1)].clone()
    };
    if let Some(reference) = schema["$ref"].as_str() {
        let target = root.pointer(reference.trim_start_matches('#')).unwrap();
        return example(target, root, variant);
    }
    if !schema["const"].is_null() {
        return schema["const"].clone();
    }
    if schema["enum"].is_array() {
        return pick(&schema["enum"]);
    }
    if schema["anyOf"].is_array() && !schema["properties"].is_object() {
    // A typed object may constrain its fields with anyOf. The example
    // needs all properties of the object, including the required ones.
    if schema["anyOf"].is_array() && schema["type"] != "object" {
        return example(&pick(&schema["anyOf"]), root, variant);
    }
    // Settings that may be left empty are `["array", "null"]`.
    let kind = schema["type"].as_str().or(schema["type"][0].as_str());
    match kind {
        Some("boolean") => variant.is_multiple_of(2).into(),
        Some("integer") => {
            let minimum = schema["minimum"].as_u64().unwrap_or(0);
            (minimum + variant as u64 + 1).into()
        }
        Some("string") => "src/**".into(),
        Some("array") => example_items(&schema["items"], root, variant).into(),
        Some("object") => example_object(schema, root, variant).into(),
        _ => panic!("no example for {schema}"),
    }
}

/// One item, or one for each alternative of an item that has them.
fn example_items(item: &Value, root: &Value, variant: usize) -> Vec<Value> {
    let full = example(item, root, variant);
    let Some(alternatives) = item["oneOf"].as_array() else {
        return vec![full];
    };
    let required = |alternative: &Value| alternative["required"][0].as_str().unwrap().to_string();
    let keys: Vec<String> = alternatives.iter().map(required).collect();
    keys.iter()
        .map(|kept| {
            let mut one = full.as_object().unwrap().clone();
            one.retain(|key, _| key == kept || !keys.contains(key));
            one.into()
        })
        .collect()
}

fn example_object(schema: &Value, root: &Value, variant: usize) -> Map<String, Value> {
    let empty = Map::new();
    let properties = schema["properties"].as_object().unwrap_or(&empty);
    let mut object: Map<String, Value> = properties
        .iter()
        .map(|(key, property)| (key.clone(), example(property, root, variant)))
        .collect();
    let additional = &schema["additionalProperties"];
    if additional.is_object() {
        object.insert("api".into(), example(additional, root, variant));
    }
    object
}

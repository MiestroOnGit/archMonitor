//! JSON Schema for the config, so editors can complete and check it.
//!
//! The schema is built from the same rule list and field table that
//! [`super::validate`] uses, and `tests/config_schema.rs` compares the two. A
//! setting may be `null`, because a YAML key whose entries are all commented out
//! counts as not set.

use super::validate::{rule_fields, MIN_TOKENS};
use super::BUILTIN_RULE_IDS;
use crate::encapsulation::known_encapsulation_languages;
use crate::rules::rule_summary;
use serde_json::{json, Map, Value};

pub const SCHEMA_URL: &str =
    "https://miestroongit.github.io/archMonitor/assets/archmonitor.schema.json";

/// The schema as pretty-printed JSON.
pub fn config_schema() -> String {
    let severity = json!({ "enum": ["error", "warn", "off", null] });
    let schema = json!({
        "$schema": "http://json-schema.org/draft-07/schema#",
        "$id": SCHEMA_URL,
        "title": "archMonitor config",
        "type": ["object", "null"],
        "additionalProperties": false,
        "properties": {
            "version": described(json!({ "const": 1 }), "Config schema version."),
            "roots": described(strings(), "Source roots, relative to the project root."),
            "severity": described(severity.clone(), "Severity of rules that do not set their own."),
            "exclude": described(strings(), "Globs of files that no rule checks."),
            "exclude_from": described(json!({ "type": ["string", "null"] }), "File with one exclude glob per line."),
            "respect_gitignore": described(
                json!({ "type": "boolean", "default": true }),
                "Skip files that .gitignore names.",
            ),
            "rules": { "$ref": "#/definitions/rules" },
            "overrides": {
                "type": ["array", "null"],
                "items": override_schema(&severity),
            },
            "encapsulation": { "$ref": "#/definitions/encapsulation" },
            "baseline": baseline_schema(),
            "change_check": change_check_schema(),
            "scip": scip_schema(),
            "build_rules": build_rules_schema(&severity),
            "build_configurations": super::builds::schema(),
        },
        "definitions": {
            "rules": rules_schema(&severity, false),
            "encapsulation": encapsulation_schema(),
        },
    });
    format!("{schema:#}\n")
}

fn baseline_schema() -> Value {
    let growth = json!({ "anyOf": [
        { "type": ["integer", "null"], "minimum": 0 },
        { "const": "any" },
    ] });
    json!({
        "type": ["object", "null"],
        "additionalProperties": false,
        "properties": {
            "growth": described(
                growth,
                "Percent by which an accepted finding may get worse, or any. 10 when not set.",
            ),
        },
    })
}

fn change_check_schema() -> Value {
    let response = json!({ "enum": ["fail", "report", null] });
    json!({
        "type": ["object", "null"],
        "additionalProperties": false,
        "properties": {
            "loosened_rules": described(
                response.clone(),
                "What check --base does with findings that changed rules accept. fail when not set.",
            ),
            "ignore_comments": described(
                response,
                "What check --base does with findings that new comments accept. fail when not set.",
            ),
        },
    })
}

fn scip_schema() -> Value {
    json!({
        "type": ["object", "null"],
        "additionalProperties": false,
        "properties": {
            "mode": described(
                json!({ "enum": ["off", "auto", "required"], "default": "auto" }),
                "Skip indexes, use available indexes, or require coverage of every source file.",
            ),
            "indexes": described(
                strings(),
                "SCIP indexes for imports, implementations, injected types and unused code. Paths are relative to the project root.",
            ),
        },
    })
}

fn override_schema(severity: &Value) -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "languages": strings(),
            "paths": strings(),
            "severity": severity,
            "rules": rules_schema(severity, true),
            "encapsulation": { "$ref": "#/definitions/encapsulation" },
        },
    })
}

fn build_rules_schema(severity: &Value) -> Value {
    let rules: Map<String, Value> = super::builds::BUILD_RULES
        .iter()
        .map(|id| (id.to_string(), rule_schema(id, severity, false)))
        .collect();
    json!({ "type": ["object","null"],"properties":rules,"additionalProperties":false })
}

fn rules_schema(severity: &Value, in_override: bool) -> Value {
    let mut rules: Map<String, Value> = BUILTIN_RULE_IDS
        .iter()
        .map(|id| (id.to_string(), rule_schema(id, severity, in_override)))
        .collect();
    if in_override {
        rules.insert(
            "severity".into(),
            json!({ "enum": ["error", "warn", "off"] }),
        );
    }
    json!({ "type": ["object", "null"], "additionalProperties": false, "properties": rules })
}

fn rule_schema(id: &str, severity: &Value, in_override: bool) -> Value {
    let fields = rule_fields(id);
    let mut properties = Map::new();
    properties.insert("enabled".into(), json!({ "type": ["boolean", "null"] }));
    properties.insert("severity".into(), severity.clone());
    properties.insert("exclude".into(), strings());
    for field in fields {
        properties.insert(field.to_string(), field_schema(field));
    }
    if id == "no_unreachable_files" && !in_override {
        return described(
            json!({ "anyOf": [
            {"const":false},
            {"type":"object","additionalProperties":false,"properties":properties,
             "anyOf":[
                {"required":["entry_files"],"properties":{"entry_files":{"type":"array"}}},
                {"required":["enabled"],"properties":{"enabled":{"const":false}}},
                {"required":["severity"],"properties":{"severity":{"const":"off"}}}
             ]}
        ] }),
            rule_summary(id),
        );
    }
    let mut forms = vec![json!({ "type": "boolean" })];
    if fields.iter().any(|field| matches!(*field, "min" | "max")) {
        forms.push(json!({ "type": "integer", "minimum": 0 }));
    }
    forms.push(json!({
        "type": "object",
        "additionalProperties": false,
        "properties": properties,
    }));
    if matches!(id, "max_package_fan_in" | "max_go_exported_types") {
        forms[0] = json!({"const": false});
        forms[2]["anyOf"] = json!([
            {"required":["max"],"properties":{"max":{"type":"integer"}}},
            {"required":["enabled"], "properties":{"enabled":{"const":false}}},
            {"required":["severity"], "properties":{"severity":{"const":"off"}}}
        ]);
    }
    described(json!({ "anyOf": forms }), rule_summary(id))
}

fn field_schema(field: &str) -> Value {
    match field {
        "ports" => strings(),
        "only" => json!({"enum":["structs","interfaces","no_functions",null]}),
        "shared" => strings(),
        "parents" => strings(),
        "project_prefixes" => strings(),
        "targets" => json!({"type":["array","null"],"items":{
         "type":"object","additionalProperties":false,"required":["allow"],
         "properties":{"to":{"type":"string"},"external":{"type":"string"},"include_children":{"type":"boolean"},"allow":{"type":"array","items":{"type":"string"}}},
         "oneOf":[{"required":["to"]},{"required":["external"]}]
        }}),
        "min" | "max" => json!({ "type": ["integer", "null"], "minimum": 0 }),
        "min_tokens" => json!({ "type": ["integer", "null"], "minimum": MIN_TOKENS }),
        "entry_files" => {
            json!({"type":["array","null"],"minItems":1,"items":{"type":"string","minLength":1}})
        }
        "test_paths" => {
            json!({ "type": ["array", "null"], "minItems": 1, "items": { "type": "string" } })
        }
        "layers" | "entry_points" => strings(),
        "may_depend_on" => json!({ "type": ["object", "null"], "additionalProperties": strings() }),
        "forbidden" => json!({
            "type": ["array", "null"],
            "items": {
                "type": "object",
                "additionalProperties": false,
                "required": ["from"],
                "properties": {
                    "from": described(json!({ "type": "string" }), "Glob of the depending package."),
                    "to": described(json!({ "type": "string" }), "Glob of a package in the project."),
                    "external": described(json!({ "type": "string" }), "Glob of a library."),
                    "indirect": described(
                        json!({ "type": "boolean" }),
                        "Whether paths through other packages count too.",
                    ),
                },
                "oneOf": [{ "required": ["to"] }, { "required": ["external"] }],
            },
        }),
        _ => json!({ "type": ["boolean", "null"] }),
    }
}

fn encapsulation_schema() -> Value {
    let entries: Map<String, Value> = known_encapsulation_languages()
        .iter()
        .map(|language| (language.to_string(), strings()))
        .collect();
    json!({
        "type": ["object", "null"],
        "additionalProperties": false,
        "properties": {
            "modules": {"type":["array","null"],"items":{"type":"object","additionalProperties":false,"required":["root"],"properties":{
                "root":{"type":"string"},"packages":strings(),"files":strings()
            }}},
            "internal_names": strings(),
            "public_entries": { "type": ["object", "null"], "properties": entries, "additionalProperties": strings() },
        },
    })
}

fn strings() -> Value {
    json!({ "type": ["array", "null"], "items": { "type": "string" } })
}

fn described(mut schema: Value, text: &str) -> Value {
    schema["description"] = text.into();
    schema
}

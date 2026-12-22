use archmonitor_core::{config_schema, BUILTIN_RULE_IDS};
use serde_json::Value;

const PUBLISHED: &str = include_str!("../../../docs-site/assets/archmonitor.schema.json");

#[test]
fn published_schema_is_up_to_date() {
    assert_eq!(
        config_schema(),
        PUBLISHED.replace("\r\n", "\n"),
        "run `archmonitor schema > docs-site/assets/archmonitor.schema.json`"
    );
}

#[test]
fn schema_describes_every_rule_with_the_settings_it_reads() {
    let schema: Value = serde_json::from_str(&config_schema()).unwrap();
    let rules = &schema["definitions"]["rules"]["properties"];
    for id in BUILTIN_RULE_IDS {
        assert!(rules[id].is_object(), "{id}");
    }
    let table =
        |id: &str| rules[id]["anyOf"].as_array().unwrap().last().unwrap()["properties"].clone();
    assert!(table("max_lines_per_file")["skip_comments"].is_object());
    assert!(table("max_lines_per_file")["layers"].is_null());
    assert!(table("forbidden_dependencies")["forbidden"].is_object());
}

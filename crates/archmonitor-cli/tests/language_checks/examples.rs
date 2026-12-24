//! Cases taken from the documentation examples in `docs-site/examples`.

use super::harness::{Case, Expect};
use archmonitor_core::BUILTIN_RULE_IDS;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const CONFIG: &str = "archmonitor.yaml";

pub fn cases(language: &'static str) -> Vec<Case> {
    BUILTIN_RULE_IDS
        .iter()
        .flat_map(|rule| cases_of(language, rule))
        .collect()
}

pub fn cases_of(language: &'static str, rule: &'static str) -> [Case; 2] {
    let pair = &read(rule)["languages"][language];
    let failing = if pair["expect_fail"] == true {
        Expect::Finding
    } else {
        Expect::Clean
    };
    [("pass", Expect::Clean), ("fail", failing)]
        .map(|(outcome, expect)| case(language, rule, outcome, expect, &pair[outcome]))
}

fn read(rule: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs-site/examples")
        .join(format!("{rule}.json"));
    let text = std::fs::read_to_string(&path).expect("rule example");
    serde_json::from_str(&text).expect("rule example JSON")
}

fn case(
    language: &'static str,
    rule: &'static str,
    outcome: &'static str,
    expect: Expect,
    example: &Value,
) -> Case {
    let mut files: BTreeMap<String, String> =
        serde_json::from_value(example["files"].clone()).expect("example files");
    Case {
        language,
        rule,
        name: outcome,
        expect,
        config: files.remove(CONFIG).expect("example config"),
        files: files.into_iter().collect(),
    }
}

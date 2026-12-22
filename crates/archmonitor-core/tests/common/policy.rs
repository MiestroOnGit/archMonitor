use archmonitor_core::{
    builtin_rules, ArchGraph, ConfigFormat, LoadedConfig, PolicyIndex, RawConfig, RuleEngine,
    RuleValue, Severity,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn evaluate(graph: &ArchGraph, policies: &PolicyIndex) -> Vec<archmonitor_core::Finding> {
    RuleEngine::new(builtin_rules()).evaluate(graph, policies)
}

pub fn findings_for(
    findings: Vec<archmonitor_core::Finding>,
    rule_id: &str,
) -> Vec<archmonitor_core::Finding> {
    findings
        .into_iter()
        .filter(|finding| finding.rule_id == rule_id)
        .collect()
}

pub fn loaded_config(rules: BTreeMap<String, RuleValue>) -> LoadedConfig {
    let raw = RawConfig {
        severity: Some(Severity::Warn),
        rules,
        ..RawConfig::default()
    };
    LoadedConfig {
        path: PathBuf::from("archmonitor.yaml"),
        format: ConfigFormat::Yaml,
        ignored_toml: None,
        raw,
        exclude_patterns: Vec::new(),
        nested: Vec::new(),
    }
}

pub fn policies_from_values(pairs: &[(&str, RuleValue)]) -> PolicyIndex {
    let mut rules = BTreeMap::new();
    for (id, value) in pairs {
        rules.insert((*id).to_string(), value.clone());
    }
    PolicyIndex::new(loaded_config(rules))
}

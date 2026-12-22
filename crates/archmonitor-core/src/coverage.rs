//! Notes about settings that load but match nothing. A typo in a layer or a
//! glob would otherwise pass as a clean check.

use crate::config::{LoadedConfig, RuleTable, RuleValue, Severity};
use crate::graph::ArchGraph;
use crate::policy_paths::any_path_matches;
use crate::rules::{package_is_in_layer, package_matches_glob, path_excluded};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn unmatched_setting_notes(config: &LoadedConfig, graph: &ArchGraph) -> Vec<String> {
    let raw = &config.raw;
    let mut notes = Vec::new();
    let mut rule_maps = vec![("rules".to_string(), &raw.rules)];
    for (index, override_cfg) in raw.overrides.iter().enumerate() {
        let scope = format!("overrides[{index}]");
        for pattern in &override_cfg.paths {
            if !any_path_matches(pattern, subjects(graph)) {
                notes.push(format!("'{pattern}' in {scope}.paths matches no file"));
            }
        }
        rule_maps.push((format!("{scope}.rules"), &override_cfg.rules));
    }
    if !rule_maps.iter().any(|(_, rules)| enables_a_rule(rules)) {
        notes.push("the config enables no rule; nothing was checked".into());
    }
    let forbidden: Vec<&RuleValue> = rule_maps
        .iter()
        .filter_map(|(_, rules)| rules.get("forbidden_dependencies"))
        .collect();
    if !forbidden.is_empty() && !forbidden.iter().any(|value| names_a_pair(value)) {
        notes.push("forbidden_dependencies names no pair; it checks nothing".into());
    }
    for (scope, rules) in rule_maps {
        for (id, value) in rules {
            if let RuleValue::Table(table) = value {
                let scope = format!("{scope}.{id}");
                table_notes(&scope, table, graph, &mut notes);
                test_path_notes(&scope, table, graph, &mut notes);
            }
        }
    }
    notes
}

fn subjects(graph: &ArchGraph) -> impl Iterator<Item = &Path> {
    graph.packages.values().flat_map(|package| {
        let files = package.files.iter().map(|file| file.as_path());
        files.chain([package.path.as_path()])
    })
}

fn enables_a_rule(rules: &BTreeMap<String, RuleValue>) -> bool {
    rules.values().any(|value| match value {
        RuleValue::Bool(enabled) => *enabled,
        RuleValue::Number(_) => true,
        RuleValue::Table(table) => {
            table.enabled != Some(false) && table.severity != Some(Severity::Off)
        }
    })
}

fn names_a_pair(value: &RuleValue) -> bool {
    matches!(value, RuleValue::Table(table) if !table.forbidden.is_empty())
}

/// Test globs replace the built-in names, so globs that match no file leave
/// `no_production_depends_on_test` with nothing to find.
fn test_path_notes(scope: &str, table: &RuleTable, graph: &ArchGraph, notes: &mut Vec<String>) {
    let Some(globs) = &table.test_paths else {
        return;
    };
    if !subjects(graph).any(|path| path_excluded(path, globs)) {
        notes.push(format!("{scope}.test_paths matches no file"));
    }
}

fn table_notes(scope: &str, table: &RuleTable, graph: &ArchGraph, notes: &mut Vec<String>) {
    let packages = || graph.packages.values();
    for layer in table.layers.iter().chain(table.may_depend_on.keys()) {
        if !packages().any(|package| package_is_in_layer(package, layer)) {
            notes.push(format!("'{layer}' in {scope} matches no package"));
        }
    }
    let globs = table
        .forbidden
        .iter()
        .flat_map(|pair| [Some(&pair.from), pair.to.as_ref()])
        .flatten();
    for glob in globs {
        if !packages().any(|package| package_matches_glob(glob, package)) {
            notes.push(format!("'{glob}' in {scope} matches no package"));
        }
    }
}

//! Notes about settings that load but match nothing. A typo in a layer or a
//! glob would otherwise pass as a clean check.

use crate::config::{LoadedConfig, RawConfig, RuleTable, RuleValue, Severity};
use crate::graph::ArchGraph;
use crate::policy::turns_on;
use crate::policy_paths::any_path_matches;
use crate::rules::{package_is_in_layer, package_matches_glob, path_excluded};
use crate::scope::{PackageNames, Scoped};
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn unmatched_setting_notes(config: &LoadedConfig, graph: &ArchGraph) -> Vec<String> {
    let mut notes = unmatched_paths(Path::new(""), &config.raw, graph);
    if !enables_a_rule(config) {
        notes.push("the config enables no rule; nothing was checked".into());
    }
    let forbidden: Vec<&RuleValue> = config
        .rule_maps()
        .filter_map(|rules| rules.get("forbidden_dependencies"))
        .collect();
    if !forbidden.is_empty() && !forbidden.iter().any(|value| names_a_pair(value)) {
        notes.push("forbidden_dependencies names no pair; it checks nothing".into());
    }
    notes.extend(unmatched_rule_settings(Path::new(""), &config.raw, graph));
    for nested in &config.nested {
        let (directory, raw) = (&nested.directory, &nested.config.raw);
        let found = unmatched_paths(directory, raw, graph)
            .into_iter()
            .chain(unmatched_rule_settings(directory, raw, graph));
        notes.extend(found.map(|note| format!("{}: {note}", nested.relative_path())));
    }
    notes
}

/// Paths of overrides that match no file. `directory` is the one of the config.
fn unmatched_paths(directory: &Path, raw: &RawConfig, graph: &ArchGraph) -> Vec<String> {
    let mut notes = Vec::new();
    for (index, override_cfg) in raw.overrides.iter().enumerate() {
        for pattern in &override_cfg.paths {
            if !any_path_matches(directory, pattern, subjects(graph)) {
                notes.push(format!(
                    "'{pattern}' in overrides[{index}].paths matches no file"
                ));
            }
        }
    }
    notes
}

fn unmatched_rule_settings(directory: &Path, raw: &RawConfig, graph: &ArchGraph) -> Vec<String> {
    let mut notes = Vec::new();
    let mut rule_maps = vec![("rules".to_string(), &raw.rules)];
    for (index, override_cfg) in raw.overrides.iter().enumerate() {
        rule_maps.push((format!("overrides[{index}].rules"), &override_cfg.rules));
    }
    for (scope, rules) in rule_maps {
        for (id, value) in rules {
            if let RuleValue::Table(table) = value {
                let scope = format!("{scope}.{id}");
                table_notes(&scope, directory, table, graph, &mut notes);
                test_path_notes(&scope, directory, table, graph, &mut notes);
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

/// Whether rules without a severity of their own are off in the whole project.
fn is_off_everywhere(config: &LoadedConfig) -> bool {
    let nested = config.nested.iter().map(|nested| &nested.config.raw);
    let overrides = [&config.raw]
        .into_iter()
        .chain(nested.clone())
        .flat_map(|raw| raw.overrides.iter().map(|item| item.severity));
    let mut others = nested.map(|raw| raw.severity).chain(overrides).flatten();
    config.raw.severity == Some(Severity::Off) && others.all(|it| it == Severity::Off)
}

/// Whether some rule can report somewhere, as the policy resolves it. An entry
/// turns its rule on. The severity comes from that entry, from another entry of
/// the rule, or from the configs and overrides around it.
fn enables_a_rule(config: &LoadedConfig) -> bool {
    let is_off = is_off_everywhere(config);
    let entries = || config.rule_maps().flatten();
    let has_severity =
        |id: &String| entries().any(|(other, value)| other == id && sets_severity(value));
    entries().any(|(id, value)| turns_on(value) && (!is_off || has_severity(id)))
}

/// Whether an entry gives its rule a severity that reports.
fn sets_severity(value: &RuleValue) -> bool {
    let severity = match value {
        RuleValue::Table(table) => table.severity,
        _ => None,
    };
    severity.is_some_and(|severity| severity != Severity::Off)
}

fn names_a_pair(value: &RuleValue) -> bool {
    matches!(value, RuleValue::Table(table) if table.forbidden.iter().flatten().next().is_some())
}

/// Test globs replace the built-in names, so globs that match no file leave
/// `no_production_depends_on_test` with nothing to find.
fn test_path_notes(
    scope: &str,
    directory: &Path,
    table: &RuleTable,
    graph: &ArchGraph,
    notes: &mut Vec<String>,
) {
    let Some(globs) = &table.test_paths else {
        return;
    };
    let globs = Scoped::new(directory, globs.clone());
    if !subjects(graph).any(|path| path_excluded(path, &globs)) {
        notes.push(format!("{scope}.test_paths matches no file"));
    }
}

fn table_notes(
    scope: &str,
    directory: &Path,
    table: &RuleTable,
    graph: &ArchGraph,
    notes: &mut Vec<String>,
) {
    let packages = || {
        let packages = graph.packages.values();
        packages.map(|package| PackageNames::new(directory, package))
    };
    let layers = table.layers.iter().flatten();
    let keys = table.may_depend_on.iter().flat_map(BTreeMap::keys);
    for layer in layers.chain(keys) {
        if !packages().any(|package| package_is_in_layer(&package, layer)) {
            notes.push(format!("'{layer}' in {scope} matches no package"));
        }
    }
    let globs = table
        .forbidden
        .iter()
        .flatten()
        .flat_map(|pair| [Some(&pair.from), pair.to.as_ref()])
        .flatten();
    for glob in globs {
        if !packages().any(|package| package_matches_glob(glob, &package)) {
            notes.push(format!("'{glob}' in {scope} matches no package"));
        }
    }
}

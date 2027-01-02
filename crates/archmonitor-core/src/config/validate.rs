//! Checks that a parsed config means what its author expects.
//!
//! A misspelled rule or a glob that does not compile would otherwise turn a
//! check off without a word.

use super::rule::{RuleTable, RuleValue, Severity};
use super::{RawConfig, BUILTIN_RULE_IDS, WARN_ONLY_RULE_IDS};
use globset::Glob;
use std::collections::BTreeMap;

/// Largest edit distance still offered as a "did you mean" suggestion.
const SUGGESTION_DISTANCE: usize = 4;

pub(super) fn validate(raw: &RawConfig, exclude_patterns: &[String]) -> Result<(), String> {
    for (name, build) in &raw.build_configurations {
        build.validate(name)?;
    }
    validate_globs("exclude", exclude_patterns)?;
    validate_rules("rules", &raw.rules)?;
    for id in raw.build_rules.keys() {
        if !super::builds::BUILD_RULES.contains(&id.as_str()) {
            return Err(format!("build_rules does not support {id}"));
        }
    }
    validate_rules("build_rules", &raw.build_rules)?;
    for (index, override_cfg) in raw.overrides.iter().enumerate() {
        let scope = format!("overrides[{index}]");
        validate_globs(&format!("{scope}.paths"), &override_cfg.paths)?;
        validate_rules(&format!("{scope}.rules"), &override_cfg.rules)?;
    }
    Ok(())
}

fn validate_rules(scope: &str, rules: &BTreeMap<String, RuleValue>) -> Result<(), String> {
    for (id, value) in rules {
        if !BUILTIN_RULE_IDS.contains(&id.as_str()) {
            return Err(unknown_rule(scope, id));
        }
        validate_rule(&format!("{scope}.{id}"), id, value)?;
    }
    Ok(())
}

fn unknown_rule(scope: &str, id: &str) -> String {
    let mut message = format!("unknown rule '{id}' in {scope}");
    match closest_rule(id) {
        Some(suggestion) => message.push_str(&format!("; did you mean '{suggestion}'?")),
        None => message.push_str("; run `archmonitor rules` to list the rule ids"),
    }
    message
}

fn closest_rule(id: &str) -> Option<&'static str> {
    BUILTIN_RULE_IDS
        .iter()
        .map(|candidate| (edit_distance(id, candidate), *candidate))
        .filter(|(distance, _)| *distance <= SUGGESTION_DISTANCE)
        .min()
        .map(|(_, candidate)| candidate)
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, b) in right.iter().enumerate() {
            let substitute = diagonal + usize::from(a != *b);
            diagonal = row[j + 1];
            row[j + 1] = substitute.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[right.len()]
}

fn validate_rule(scope: &str, id: &str, value: &RuleValue) -> Result<(), String> {
    if matches!(id, "max_package_fan_in" | "max_go_exported_types") && value.turns_on() {
        let capped = matches!(value, RuleValue::Number(_))
            || matches!(value, RuleValue::Table(table) if table.max.is_some());
        if !capped {
            return Err(format!("{scope} requires an explicit max"));
        }
    }
    if id == "no_unreachable_files"
        && scope.starts_with("rules.")
        && value.turns_on()
        && !matches!(value, RuleValue::Table(table) if table.entry_files.is_some())
    {
        return Err(format!(
            "{scope}.entry_files needs at least one production file glob"
        ));
    }
    match value {
        RuleValue::Bool(_) => Ok(()),
        RuleValue::Number(_) if takes_number(id) => Ok(()),
        RuleValue::Number(_) => Err(format!("{scope} takes true or a table, not a number")),
        RuleValue::Table(table) => validate_table(scope, id, table),
    }
}

fn validate_table(scope: &str, id: &str, table: &RuleTable) -> Result<(), String> {
    for (field, present) in set_fields(table) {
        if present && !rule_fields(id).contains(&field) {
            return Err(format!("{scope} does not use '{field}'"));
        }
    }
    if table.severity == Some(Severity::Error) && WARN_ONLY_RULE_IDS.contains(&id) {
        return Err(format!(
            "{scope}.severity cannot be 'error', because this rule only warns"
        ));
    }
    validate_globs(
        &format!("{scope}.exclude"),
        table.exclude.as_deref().unwrap_or_default(),
    )?;
    if let Some(test_paths) = &table.test_paths {
        if test_paths.is_empty() {
            return Err(format!("{scope}.test_paths needs at least one glob"));
        }
        validate_globs(&format!("{scope}.test_paths"), test_paths)?;
    }
    if let Some(only) = &table.only {
        if !matches!(only.as_str(), "structs" | "interfaces" | "no_functions") {
            return Err(format!(
                "{scope}.only must be structs, interfaces or no_functions"
            ));
        }
    }
    for (key, patterns) in [("ports", &table.ports), ("shared", &table.shared)] {
        validate_globs(
            &format!("{scope}.{key}"),
            patterns.as_deref().unwrap_or_default(),
        )?;
    }
    validate_dependencies(scope, table)
}

fn validate_dependencies(scope: &str, table: &RuleTable) -> Result<(), String> {
    if table
        .project_prefixes
        .iter()
        .flatten()
        .any(|p| p.trim().is_empty())
    {
        return Err(format!(
            "{scope}.project_prefixes must not contain empty strings"
        ));
    }
    validate_globs(
        &format!("{scope}.entry_points"),
        table.entry_points.as_deref().unwrap_or_default(),
    )?;
    validate_entries(scope, table)?;
    if table.min_tokens.is_some_and(|min| min < MIN_TOKENS) {
        return Err(format!("{scope}.min_tokens must be at least {MIN_TOKENS}"));
    }
    validate_targets(scope, table)
}

fn check_bans(scope: &str, table: &RuleTable) -> Result<(), String> {
    for pair in table.forbidden.iter().flatten() {
        if pair.to.is_some() == pair.external.is_some() {
            return Err(format!(
                "{scope}.forbidden entries need either 'to' or 'external'"
            ));
        }
        let mut globs = vec![pair.from.clone()];
        globs.extend(pair.to.clone());
        globs.extend(pair.external.clone());
        validate_globs(&format!("{scope}.forbidden"), &globs)?;
    }
    Ok(())
}

fn validate_entries(scope: &str, table: &RuleTable) -> Result<(), String> {
    validate_globs(
        &format!("{scope}.entry_points"),
        table.entry_points.as_deref().unwrap_or_default(),
    )?;
    if let Some(entries) = &table.entry_files {
        if entries.is_empty() || entries.iter().any(|item| item.trim().is_empty()) {
            return Err(format!(
                "{scope}.entry_files needs a nonempty production file glob"
            ));
        }
        validate_globs(&format!("{scope}.entry_files"), entries)?;
    }
    Ok(())
}

/// Shorter blocks repeat everywhere, such as the head of a loop.
pub(super) const MIN_TOKENS: u64 = 20;

/// The rule-specific settings that `id` reads.
pub(super) fn rule_fields(id: &str) -> &'static [&'static str] {
    match id {
        "max_lines_per_file" => &["max", "skip_comments"],
        "no_duplicate_code" => &["min_tokens", "ignore_names", "skip_tests"],
        "no_unused_code" => &["entry_points", "skip_tests", "test_only"],
        "no_unreachable_files" => &["entry_files"],
        "no_nested_types" => &["allow_static_nested"],
        _ => dependency_fields(id),
    }
}
fn dependency_fields(id: &str) -> &'static [&'static str] {
    match id {
        "no_unresolved_project_imports" => &["skip_tests", "project_prefixes"],
        "independent_packages" => &["parents", "shared", "indirect", "skip_tests"],
        "no_private_header_leaks" => &["indirect", "skip_tests"],
        "go_package_contents" => &["only"],
        "no_type_cycles" | "no_file_cycles" | "no_package_cycles" => &["skip_type_imports"],
        "no_internal_imports" => &["allow_parent", "allow_within", "rust_crate_items"],
        "no_internal_imports" => &["allow_parent", "allow_within", "kotlin_internal"],
        "no_type_cycles" => &["skip_type_imports"],
        "no_file_cycles" => &["skip_type_imports"],
        "no_internal_imports" => &[
            "allow_parent",
            "allow_within",
            "rust_crate_items",
            "rust_public_signatures",
        ],
        "no_package_cycles" => &["skip_type_imports"],
        "no_production_depends_on_test" => &["test_paths"],
        "package_dependency_direction" => &[
            "indirect",
            "exhaustive",
            "layers",
            "may_depend_on",
            "skip_tests",
        ],
        "protected_dependencies" => &["targets", "skip_tests"],
        "forbidden_dependencies" => &["forbidden", "skip_tests"],
        _ => limit_fields(id),
    }
}

fn limit_fields(id: &str) -> &'static [&'static str] {
    match id {
        "go_interface_ownership" => &["ports"],
        _ if id.starts_with("min_") => &["min"],
        _ if id.starts_with("max_") => &["max"],
        _ => &[],
    }
}

/// Every rule-specific setting and whether the config sets it.
fn set_fields(table: &RuleTable) -> [(&'static str, bool); 28] {
    [
        ("project_prefixes", table.project_prefixes.is_some()),
        ("exhaustive", table.exhaustive.is_some()),
        ("indirect", table.indirect.is_some()),
        ("parents", table.parents.is_some()),
        ("shared", table.shared.is_some()),
        ("only", table.only.is_some()),
        ("targets", table.targets.is_some()),
        ("ports", table.ports.is_some()),
        ("min", table.min.is_some()),
        ("max", table.max.is_some()),
        ("allow_static_nested", table.allow_static_nested.is_some()),
        ("allow_parent", table.allow_parent.is_some()),
        ("allow_within", table.allow_within.is_some()),
        ("rust_crate_items", table.rust_crate_items.is_some()),
        ("kotlin_internal", table.kotlin_internal.is_some()),
        (
            "rust_public_signatures",
            table.rust_public_signatures.is_some(),
        ),
        ("skip_comments", table.skip_comments.is_some()),
        ("skip_tests", table.skip_tests.is_some()),
        ("skip_type_imports", table.skip_type_imports.is_some()),
        ("test_paths", table.test_paths.is_some()),
        ("layers", table.layers.is_some()),
        ("may_depend_on", table.may_depend_on.is_some()),
        ("forbidden", table.forbidden.is_some()),
        ("min_tokens", table.min_tokens.is_some()),
        ("ignore_names", table.ignore_names.is_some()),
        ("entry_files", table.entry_files.is_some()),
        ("entry_points", table.entry_points.is_some()),
        ("test_only", table.test_only.is_some()),
    ]
}

fn takes_number(id: &str) -> bool {
    rule_fields(id)
        .iter()
        .any(|field| matches!(*field, "min" | "max"))
}

fn validate_globs(scope: &str, patterns: &[String]) -> Result<(), String> {
    for pattern in patterns {
        Glob::new(&pattern.replace('\\', "/"))
            .map_err(|err| format!("invalid glob '{pattern}' in {scope}: {err}"))?;
    }
    Ok(())
}

fn validate_targets(scope: &str, table: &RuleTable) -> Result<(), String> {
    check_bans(scope, table)?;
    for t in table.targets.iter().flatten() {
        if t.to.is_some() == t.external.is_some() {
            return Err(format!(
                "{scope}.targets entries need either 'to' or 'external'"
            ));
        }
        for name in t.to.iter().chain(&t.external) {
            validate_globs(scope, std::slice::from_ref(name))?;
        }
    }
    Ok(())
}

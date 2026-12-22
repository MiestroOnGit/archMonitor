//! Checks that a parsed config means what its author expects.
//!
//! A misspelled rule or a glob that does not compile would otherwise turn a
//! check off without a word.

use super::rule::{RuleTable, RuleValue};
use super::{RawConfig, BUILTIN_RULE_IDS};
use globset::Glob;
use std::collections::BTreeMap;

/// Largest edit distance still offered as a "did you mean" suggestion.
const SUGGESTION_DISTANCE: usize = 4;

pub(super) fn validate(raw: &RawConfig, exclude_patterns: &[String]) -> Result<(), String> {
    validate_globs("exclude", exclude_patterns)?;
    validate_rules("rules", &raw.rules)?;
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
    match value {
        RuleValue::Bool(_) => Ok(()),
        RuleValue::Number(_) if limit_field(id).is_some() => Ok(()),
        RuleValue::Number(_) => Err(format!("{scope} takes true or a table, not a number")),
        RuleValue::Table(table) => validate_table(scope, id, table),
    }
}

fn validate_table(scope: &str, id: &str, table: &RuleTable) -> Result<(), String> {
    for (field, present, allowed) in table_fields(id, table) {
        if present && !allowed {
            return Err(format!("{scope} does not use '{field}'"));
        }
    }
    validate_globs(&format!("{scope}.exclude"), &table.exclude)?;
    if let Some(test_paths) = &table.test_paths {
        if test_paths.is_empty() {
            return Err(format!("{scope}.test_paths needs at least one glob"));
        }
        validate_globs(&format!("{scope}.test_paths"), test_paths)?;
    }
    for pair in &table.forbidden {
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

/// Every rule-specific field, whether it is set, and whether `id` reads it.
fn table_fields(id: &str, table: &RuleTable) -> [(&'static str, bool, bool); 8] {
    let direction = id == "package_dependency_direction";
    [
        ("min", table.min.is_some(), limit_field(id) == Some("min")),
        ("max", table.max.is_some(), limit_field(id) == Some("max")),
        (
            "allow_static_nested",
            table.allow_static_nested.is_some(),
            id == "no_nested_types",
        ),
        (
            "skip_comments",
            table.skip_comments.is_some(),
            id == "max_lines_per_file",
        ),
        (
            "test_paths",
            table.test_paths.is_some(),
            id == "no_production_depends_on_test",
        ),
        ("layers", !table.layers.is_empty(), direction),
        ("may_depend_on", !table.may_depend_on.is_empty(), direction),
        (
            "forbidden",
            !table.forbidden.is_empty(),
            id == "forbidden_dependencies",
        ),
    ]
}

fn limit_field(id: &str) -> Option<&'static str> {
    if id.starts_with("min_") {
        Some("min")
    } else if id.starts_with("max_") {
        Some("max")
    } else {
        None
    }
}

fn validate_globs(scope: &str, patterns: &[String]) -> Result<(), String> {
    for pattern in patterns {
        Glob::new(&pattern.replace('\\', "/"))
            .map_err(|err| format!("invalid glob '{pattern}' in {scope}: {err}"))?;
    }
    Ok(())
}

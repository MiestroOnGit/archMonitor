//! Rewrites the paths and globs of a config to the form that files and packages
//! are matched in: relative to the project root, with no `./` in front and no
//! `/` behind. `./src/api/` would otherwise match nothing.

use super::rule::{RuleTable, RuleValue};
use super::RawConfig;
use std::collections::BTreeMap;

pub(super) fn normalize(raw: &mut RawConfig) {
    normalize_rules(&mut raw.rules);
    normalize_rules(&mut raw.build_rules);
    for override_cfg in &mut raw.overrides {
        normalize_patterns(&mut override_cfg.paths);
        normalize_rules(&mut override_cfg.rules);
    }
}

pub(super) fn normalize_patterns(patterns: &mut [String]) {
    for pattern in patterns {
        *pattern = normalize_pattern(pattern);
    }
}

fn normalize_rules(rules: &mut BTreeMap<String, RuleValue>) {
    for value in rules.values_mut() {
        if let RuleValue::Table(table) = value {
            normalize_table(table);
        }
    }
}

fn normalize_table(table: &mut RuleTable) {
    let lists = [
        &mut table.parents,
        &mut table.shared,
        &mut table.exclude,
        &mut table.layers,
        &mut table.test_paths,
    ];
    for patterns in lists.into_iter().flatten() {
        normalize_patterns(patterns);
    }
    table.may_depend_on = table.may_depend_on.take().map(|entries| {
        let normalized = entries.into_iter().map(|(package, mut allowed)| {
            normalize_patterns(&mut allowed);
            (normalize_pattern(&package), allowed)
        });
        normalized.collect()
    });
    for pair in table.forbidden.iter_mut().flatten() {
        pair.from = normalize_pattern(&pair.from);
        pair.to = pair.to.as_deref().map(normalize_pattern);
    }
}

fn normalize_pattern(pattern: &str) -> String {
    let mut path = pattern.replace('\\', "/");
    while let Some(rest) = path.strip_prefix("./").or_else(|| path.strip_prefix('/')) {
        path = rest.to_string();
    }
    let trimmed = path.trim_end_matches('/');
    // `.` and `/` name the project root itself.
    if trimmed.is_empty() {
        ".".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_pattern;

    #[test]
    fn patterns_are_relative_to_the_project_root() {
        for (pattern, expected) in [
            ("src/api", "src/api"),
            ("src/api/", "src/api"),
            ("./src/api", "src/api"),
            ("/src/api/**", "src/api/**"),
            (".\\src\\api\\", "src/api"),
            ("**/api", "**/api"),
            (".", "."),
            ("./", "."),
        ] {
            assert_eq!(normalize_pattern(pattern), expected, "{pattern}");
        }
    }
}

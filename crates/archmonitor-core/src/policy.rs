use crate::config::{
    LoadedConfig, OverrideConfig, RuleTable, RuleValue, Severity, BUILTIN_RULE_IDS,
};
use crate::encapsulation::{
    default_internal_names, default_public_entries, known_encapsulation_languages,
    ResolvedEncapsulation,
};
use crate::graph::{ArchGraph, GraphPackage, GraphType};
use archmonitor_plugin_api::{slash_path, LanguageId};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Default)]
pub struct RuleParams {
    pub min: Option<u64>,
    pub max: Option<u64>,
    pub allow_static_nested: bool,
    pub layers: Vec<String>,
    pub may_depend_on: BTreeMap<String, Vec<String>>,
    pub forbidden: Vec<(String, String)>,
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ResolvedRule {
    pub id: String,
    pub enabled: bool,
    pub severity: Severity,
    pub params: RuleParams,
}

#[derive(Clone, Debug, Default)]
pub struct ResolvedPolicy {
    pub rules: BTreeMap<String, ResolvedRule>,
    pub encapsulation: ResolvedEncapsulation,
}

impl ResolvedPolicy {
    pub fn rule(&self, id: &str) -> Option<&ResolvedRule> {
        self.rules.get(id)
    }
}

/// Resolve rule and encapsulation policy for a package.
///
/// Order: top-level rules, then language overrides, then path overrides, then
/// language+path overrides. Later overrides of the same specificity win.
pub fn resolve_policy(config: &LoadedConfig, language: &LanguageId, path: &Path) -> ResolvedPolicy {
    let top_severity = config.raw.severity.unwrap_or(Severity::Warn);
    let mut policy = ResolvedPolicy {
        rules: initial_rules(top_severity),
        encapsulation: initial_encapsulation(config),
    };

    apply_rule_map(&mut policy, &config.raw.rules, top_severity);
    apply_encapsulation_config(&mut policy.encapsulation, &config.raw.encapsulation);

    let mut matching: Vec<(u8, usize, &OverrideConfig)> = config
        .raw
        .overrides
        .iter()
        .enumerate()
        .filter(|(_, override_cfg)| override_matches(override_cfg, language, path))
        .map(|(index, override_cfg)| (override_specificity(override_cfg), index, override_cfg))
        .collect();
    matching.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));

    for (_, _, override_cfg) in matching {
        let override_severity = override_cfg.severity.unwrap_or(top_severity);
        if let Some(severity) = override_cfg.severity {
            for rule in policy.rules.values_mut() {
                rule.severity = severity;
            }
        }
        apply_rule_map(&mut policy, &override_cfg.rules, override_severity);
        if let Some(encapsulation) = &override_cfg.encapsulation {
            apply_encapsulation_config(&mut policy.encapsulation, encapsulation);
        }
    }

    fill_numeric_defaults(&mut policy);
    disable_off_severity(&mut policy);
    policy
}

pub fn resolve_package_policy(config: &LoadedConfig, package: &GraphPackage) -> ResolvedPolicy {
    resolve_policy(config, &package.language, &package.path)
}

pub fn resolve_type_policy(config: &LoadedConfig, ty: &GraphType) -> ResolvedPolicy {
    resolve_policy(config, &ty.language, &ty.file)
}

/// Pre-resolved policy lookup used by rules. Rules never read YAML.
#[derive(Clone, Debug)]
pub struct PolicyIndex {
    config: LoadedConfig,
}

impl PolicyIndex {
    pub fn new(config: LoadedConfig) -> Self {
        Self { config }
    }

    pub fn config(&self) -> &LoadedConfig {
        &self.config
    }

    pub fn for_package(&self, package: &GraphPackage) -> ResolvedPolicy {
        resolve_package_policy(&self.config, package)
    }

    pub fn for_type(&self, ty: &GraphType) -> ResolvedPolicy {
        resolve_type_policy(&self.config, ty)
    }

    pub fn for_language_path(&self, language: &LanguageId, path: &Path) -> ResolvedPolicy {
        resolve_policy(&self.config, language, path)
    }

    pub fn graph_default(&self, graph: &ArchGraph) -> ResolvedPolicy {
        let language = graph
            .packages
            .values()
            .next()
            .map(|pkg| pkg.language.clone())
            .unwrap_or_else(|| LanguageId::new(""));
        resolve_policy(&self.config, &language, Path::new("."))
    }
}

fn initial_rules(severity: Severity) -> BTreeMap<String, ResolvedRule> {
    BUILTIN_RULE_IDS
        .iter()
        .map(|id| {
            (
                (*id).to_string(),
                ResolvedRule {
                    id: (*id).to_string(),
                    enabled: false,
                    severity,
                    params: RuleParams::default(),
                },
            )
        })
        .collect()
}

fn initial_encapsulation(config: &LoadedConfig) -> ResolvedEncapsulation {
    let mut public_entries = BTreeMap::new();
    for language in known_encapsulation_languages() {
        public_entries.insert(
            (*language).to_string(),
            default_public_entries(&LanguageId::new(*language)),
        );
    }
    for language in config.raw.encapsulation.public_entries.keys() {
        public_entries
            .entry(language.clone())
            .or_insert_with(|| default_public_entries(&LanguageId::new(language)));
    }
    ResolvedEncapsulation {
        internal_names: default_internal_names(),
        public_entries,
    }
}

fn apply_encapsulation_config(
    resolved: &mut ResolvedEncapsulation,
    config: &crate::config::EncapsulationConfig,
) {
    if let Some(names) = &config.internal_names {
        resolved.internal_names = names.clone();
    }
    for (language, entries) in &config.public_entries {
        resolved
            .public_entries
            .insert(language.clone(), entries.clone());
    }
}

fn apply_rule_map(
    policy: &mut ResolvedPolicy,
    rules: &BTreeMap<String, RuleValue>,
    inherited_severity: Severity,
) {
    for (id, value) in rules {
        let rule = policy
            .rules
            .entry(id.clone())
            .or_insert_with(|| ResolvedRule {
                id: id.clone(),
                enabled: false,
                severity: inherited_severity,
                params: RuleParams::default(),
            });
        apply_rule_value(rule, id, value, inherited_severity);
    }
}

fn apply_rule_value(
    rule: &mut ResolvedRule,
    id: &str,
    value: &RuleValue,
    inherited_severity: Severity,
) {
    match value {
        RuleValue::Bool(false) => {
            rule.enabled = false;
        }
        RuleValue::Bool(true) => {
            rule.enabled = true;
            if rule.severity == Severity::Off {
                rule.severity = inherited_severity;
            }
        }
        RuleValue::Number(number) => {
            rule.enabled = true;
            apply_number(rule, id, *number);
            if rule.severity == Severity::Off {
                rule.severity = inherited_severity;
            }
        }
        RuleValue::Table(table) => {
            apply_table(rule, id, table, inherited_severity);
        }
    }
}

fn apply_table(rule: &mut ResolvedRule, id: &str, table: &RuleTable, inherited_severity: Severity) {
    if let Some(enabled) = table.enabled {
        rule.enabled = enabled;
    } else if !rule.enabled {
        rule.enabled = true;
    }
    if let Some(severity) = table.severity {
        rule.severity = severity;
    } else if rule.severity == Severity::Off {
        rule.severity = inherited_severity;
    }
    if let Some(min) = table.min {
        rule.params.min = Some(min);
        if table.enabled.is_none() {
            rule.enabled = true;
        }
    }
    if let Some(max) = table.max {
        rule.params.max = Some(max);
        if table.enabled.is_none() {
            rule.enabled = true;
        }
    }
    if let Some(allow) = table.allow_static_nested {
        rule.params.allow_static_nested = allow;
    }
    if !table.layers.is_empty() {
        rule.params.layers = table.layers.clone();
    }
    if !table.may_depend_on.is_empty() {
        rule.params.may_depend_on = table.may_depend_on.clone();
    }
    if !table.forbidden.is_empty() {
        rule.params.forbidden = table
            .forbidden
            .iter()
            .map(|item| (item.from.clone(), item.to.clone()))
            .collect();
    }
    if !table.exclude.is_empty() {
        rule.params.exclude = table.exclude.clone();
    }
    let _ = id;
}

fn apply_number(rule: &mut ResolvedRule, id: &str, number: u64) {
    if id.starts_with("min_") {
        rule.params.min = Some(number);
    } else {
        rule.params.max = Some(number);
    }
}

fn fill_numeric_defaults(policy: &mut ResolvedPolicy) {
    for rule in policy.rules.values_mut() {
        if !rule.enabled {
            continue;
        }
        match rule.id.as_str() {
            "min_interface_implementations" if rule.params.min.is_none() => {
                rule.params.min = Some(1);
            }
            "max_package_width" if rule.params.max.is_none() => {
                rule.params.max = Some(20);
            }
            "max_package_depth" if rule.params.max.is_none() => {
                rule.params.max = Some(8);
            }
            "max_injected_dependencies" if rule.params.max.is_none() => {
                rule.params.max = Some(8);
            }
            "max_types_per_file" if rule.params.max.is_none() => {
                rule.params.max = Some(8);
            }
            "max_lines_per_file" if rule.params.max.is_none() => {
                rule.params.max = Some(400);
            }
            "max_function_lines" if rule.params.max.is_none() => {
                rule.params.max = Some(80);
            }
            "max_nesting_depth" if rule.params.max.is_none() => {
                rule.params.max = Some(4);
            }
            "max_cyclomatic_complexity" if rule.params.max.is_none() => {
                rule.params.max = Some(15);
            }
            _ => {}
        }
    }
}

fn disable_off_severity(policy: &mut ResolvedPolicy) {
    for rule in policy.rules.values_mut() {
        if rule.severity == Severity::Off {
            rule.enabled = false;
        }
    }
}

fn override_specificity(override_cfg: &OverrideConfig) -> u8 {
    match (
        !override_cfg.languages.is_empty(),
        !override_cfg.paths.is_empty(),
    ) {
        (true, true) => 3,
        (false, true) => 2,
        (true, false) => 1,
        (false, false) => 0,
    }
}

fn override_matches(override_cfg: &OverrideConfig, language: &LanguageId, path: &Path) -> bool {
    let language_ok = override_cfg.languages.is_empty()
        || override_cfg
            .languages
            .iter()
            .any(|item| item == language.as_str());
    if !language_ok {
        return false;
    }
    if override_cfg.paths.is_empty() {
        return true;
    }
    path_matches_any(path, &override_cfg.paths)
}

fn path_matches_any(path: &Path, patterns: &[String]) -> bool {
    let Ok(globs) = compile_path_globs(patterns) else {
        return false;
    };
    let slash = slash_path(path);
    if glob_matches_path(&globs, &slash) {
        return true;
    }
    false
}

fn compile_path_globs(patterns: &[String]) -> Result<GlobSet, globset::Error> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        builder.add(Glob::new(&pattern.replace('\\', "/"))?);
        if !pattern.contains('*') && !pattern.contains('?') && !pattern.contains('[') {
            builder.add(Glob::new(&format!("{}/**", pattern.replace('\\', "/")))?);
        }
    }
    builder.build()
}

fn glob_matches_path(globs: &GlobSet, slash: &str) -> bool {
    if slash.is_empty() {
        return globs.is_match(".") || globs.is_match("");
    }
    if globs.is_match(slash) {
        return true;
    }
    // Directory packages should match `dir/**` even when the path is `dir`.
    if globs.is_match(format!("{slash}/__archmonitor__")) {
        return true;
    }
    let mut current = Path::new(slash);
    while let Some(parent) = current.parent() {
        let parent_slash = slash_path(parent);
        if parent_slash.is_empty() {
            break;
        }
        if globs.is_match(&parent_slash) {
            return true;
        }
        current = parent;
    }
    false
}

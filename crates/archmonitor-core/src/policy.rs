use crate::config::ProtectedTarget;
use crate::config::{
    ForbiddenDependency, LoadedConfig, RuleTable, RuleValue, Severity, BUILTIN_RULE_IDS,
    WARN_ONLY_RULE_IDS,
};
use crate::encapsulation::{
    default_internal_names, default_public_entries, known_encapsulation_languages,
    ResolvedEncapsulation,
};
use crate::graph::{GraphPackage, GraphType};
use crate::policy_paths::Overrides;
use crate::scope::Scoped;
use archmonitor_plugin_api::LanguageId;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug)]
pub struct RuleParams {
    pub ports: Scoped<Vec<String>>,
    pub only: String,
    pub shared: Scoped<Vec<String>>,
    pub parents: Scoped<Vec<String>>,
    pub indirect: bool,
    pub exhaustive: bool,
    pub project_prefixes: Vec<String>,
    pub targets: Scoped<Vec<ProtectedTarget>>,
    pub min: Option<u64>,
    pub max: Option<u64>,
    pub allow_static_nested: bool,
    /// Let a package import the internal packages right below it.
    pub allow_parent: bool,
    /// Let packages inside one internal package import each other.
    pub allow_within: bool,
    pub rust_crate_items: bool,
    pub kotlin_internal: bool,
    pub rust_public_signatures: bool,
    pub skip_comments: bool,
    /// Leave out imports in test code.
    pub skip_tests: bool,
    /// Leave out imports that are gone at run time.
    pub skip_type_imports: bool,
    /// Globs of test files. Empty means the naming habits of each language.
    pub test_paths: Scoped<Vec<String>>,
    pub layers: Scoped<Vec<String>>,
    pub may_depend_on: Scoped<BTreeMap<String, Vec<String>>>,
    pub forbidden: Scoped<Vec<ForbiddenDependency>>,
    /// The shortest block that counts as a copy.
    pub min_tokens: u64,
    /// Treat all names as the same one, and all literals too.
    pub ignore_names: bool,
    /// Globs of functions that something outside the code calls.
    pub entry_points: Vec<String>,
    pub test_only: bool,
    pub entry_files: Scoped<Vec<String>>,
    pub exclude: Scoped<Vec<String>>,
}

impl Default for RuleParams {
    fn default() -> Self {
        Self {
            project_prefixes: Default::default(),
            exhaustive: Default::default(),
            indirect: Default::default(),
            parents: Default::default(),
            shared: Default::default(),
            only: Default::default(),
            targets: Default::default(),
            ports: Default::default(),
            min: None,
            max: None,
            allow_static_nested: false,
            allow_parent: true,
            allow_within: true,
            rust_crate_items: false,
            kotlin_internal: false,
            rust_public_signatures: false,
            skip_comments: true,
            skip_tests: true,
            skip_type_imports: false,
            test_paths: Scoped::default(),
            layers: Scoped::default(),
            may_depend_on: Scoped::default(),
            forbidden: Scoped::default(),
            min_tokens: 100,
            ignore_names: false,
            entry_points: Vec::new(),
            test_only: false,
            entry_files: Scoped::default(),
            exclude: Scoped::default(),
        }
    }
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
/// language+path overrides. Later overrides of the same specificity win. Each
/// nested config above `path` then does the same, parents first.
pub fn resolve_policy(config: &LoadedConfig, language: &LanguageId, path: &Path) -> ResolvedPolicy {
    let overrides = Overrides::new(config);
    let matching = overrides.matching(language, path);
    resolve_with_overrides(config, &overrides, &matching)
}

/// Resolve the policy of every subject that the given overrides match.
fn resolve_with_overrides(
    config: &LoadedConfig,
    overrides: &Overrides,
    matching: &[usize],
) -> ResolvedPolicy {
    let mut top_severity = config.raw.severity.unwrap_or(Severity::Warn);
    let mut policy = ResolvedPolicy {
        rules: initial_rules(top_severity),
        encapsulation: initial_encapsulation(config),
    };

    let root = Path::new("");
    apply_rule_map(&mut policy, root, &config.raw.rules, top_severity);
    apply_encapsulation_config(&mut policy.encapsulation, &config.raw.encapsulation, root);

    for index in matching {
        let item = overrides.get(*index);
        let override_cfg = &item.settings;
        let override_severity = override_cfg.severity.unwrap_or(top_severity);
        if let Some(severity) = override_cfg.severity {
            // A rule that is off stays off, whatever its severity.
            for rule in policy.rules.values_mut() {
                rule.severity = severity;
            }
        }
        if item.is_nested_config {
            top_severity = override_severity;
        }
        apply_rule_map(
            &mut policy,
            &item.directory,
            &override_cfg.rules,
            override_severity,
        );
        if let Some(encapsulation) = &override_cfg.encapsulation {
            apply_encapsulation_config(&mut policy.encapsulation, encapsulation, &item.directory);
        }
    }

    fill_numeric_defaults(&mut policy);
    settle_severities(&mut policy);
    policy
}

/// Pre-resolved policy lookup used by rules. Rules never read YAML.
///
/// Two subjects that the same overrides match share one policy, so a policy is
/// resolved once per combination and not once per package.
#[derive(Debug)]
pub struct PolicyIndex {
    config: LoadedConfig,
    overrides: Overrides,
    resolved: Mutex<HashMap<Vec<usize>, Arc<ResolvedPolicy>>>,
}

impl PolicyIndex {
    pub fn new(config: LoadedConfig) -> Self {
        Self {
            overrides: Overrides::new(&config),
            config,
            resolved: Mutex::default(),
        }
    }

    pub fn config(&self) -> &LoadedConfig {
        &self.config
    }

    /// The policy of the root config, without any override.
    pub(crate) fn for_everything(&self) -> ResolvedPolicy {
        resolve_with_overrides(&self.config, &self.overrides, &[])
    }

    pub fn for_package(&self, package: &GraphPackage) -> Arc<ResolvedPolicy> {
        self.for_language_path(&package.language, &package.path)
    }

    pub fn for_type(&self, ty: &GraphType) -> Arc<ResolvedPolicy> {
        self.for_language_path(&ty.language, &ty.file)
    }

    pub fn for_language_path(&self, language: &LanguageId, path: &Path) -> Arc<ResolvedPolicy> {
        let matching = self.overrides.matching(language, path);
        let mut resolved = self
            .resolved
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let policy = resolved.entry(matching).or_insert_with_key(|matching| {
            Arc::new(resolve_with_overrides(
                &self.config,
                &self.overrides,
                matching,
            ))
        });
        Arc::clone(policy)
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
        modules: Scoped::default(),
        internal_names: default_internal_names(),
        public_entries,
    }
}

fn apply_encapsulation_config(
    resolved: &mut ResolvedEncapsulation,
    config: &crate::config::EncapsulationConfig,
    directory: &Path,
) {
    overwrite_scoped(&mut resolved.modules, directory, &config.modules);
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
    directory: &Path,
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
        apply_rule_value(rule, directory, id, value, inherited_severity);
    }
}

fn apply_rule_value(
    rule: &mut ResolvedRule,
    directory: &Path,
    id: &str,
    value: &RuleValue,
    inherited_severity: Severity,
) {
    rule.enabled = value.turns_on();
    let mut own_severity = None;
    match value {
        RuleValue::Bool(_) => {}
        RuleValue::Number(number) => apply_number(rule, id, *number),
        RuleValue::Table(table) => {
            own_severity = table.severity.filter(|severity| *severity != Severity::Off);
            apply_table(&mut rule.params, directory, table);
        }
    }
    if let Some(severity) = own_severity {
        rule.severity = severity;
    } else if rule.enabled && rule.severity == Severity::Off {
        rule.severity = inherited_severity;
    }
}

fn apply_table(params: &mut RuleParams, directory: &Path, table: &RuleTable) {
    if let Some(min) = table.min {
        params.min = Some(min);
    }
    if let Some(max) = table.max {
        params.max = Some(max);
    }
    overwrite_if_configured(&mut params.project_prefixes, &table.project_prefixes);
    overwrite_if_configured(&mut params.exhaustive, &table.exhaustive);
    overwrite_if_configured(&mut params.indirect, &table.indirect);
    overwrite_scoped(&mut params.parents, directory, &table.parents);
    overwrite_scoped(&mut params.shared, directory, &table.shared);
    overwrite_if_configured(&mut params.only, &table.only);
    overwrite_scoped(&mut params.targets, directory, &table.targets);
    overwrite_scoped(&mut params.ports, directory, &table.ports);
    overwrite_if_configured(&mut params.min_tokens, &table.min_tokens);
    overwrite_if_configured(&mut params.ignore_names, &table.ignore_names);
    overwrite_if_configured(&mut params.test_only, &table.test_only);
    overwrite_if_configured(&mut params.entry_points, &table.entry_points);
    overwrite_if_configured(&mut params.allow_static_nested, &table.allow_static_nested);
    overwrite_if_configured(&mut params.allow_parent, &table.allow_parent);
    overwrite_if_configured(&mut params.allow_within, &table.allow_within);
    overwrite_if_configured(&mut params.rust_crate_items, &table.rust_crate_items);
    overwrite_if_configured(&mut params.kotlin_internal, &table.kotlin_internal);
    overwrite_if_configured(
        &mut params.rust_public_signatures,
        &table.rust_public_signatures,
    );
    overwrite_if_configured(&mut params.skip_comments, &table.skip_comments);
    overwrite_if_configured(&mut params.skip_tests, &table.skip_tests);
    overwrite_if_configured(&mut params.skip_type_imports, &table.skip_type_imports);
    overwrite_scoped(&mut params.entry_files, directory, &table.entry_files);
    overwrite_scoped(&mut params.test_paths, directory, &table.test_paths);
    overwrite_scoped(&mut params.layers, directory, &table.layers);
    overwrite_scoped(&mut params.may_depend_on, directory, &table.may_depend_on);
    overwrite_scoped(&mut params.forbidden, directory, &table.forbidden);
    overwrite_scoped(&mut params.exclude, directory, &table.exclude);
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

fn settle_severities(policy: &mut ResolvedPolicy) {
    for rule in policy.rules.values_mut() {
        if rule.severity == Severity::Error && WARN_ONLY_RULE_IDS.contains(&rule.id.as_str()) {
            rule.severity = Severity::Warn;
        }
        if rule.severity == Severity::Off {
            rule.enabled = false;
        }
    }
}

fn overwrite_if_configured<T: Clone>(current: &mut T, configured: &Option<T>) {
    if let Some(value) = configured {
        *current = value.clone();
    }
}

fn overwrite_scoped<T: Clone>(current: &mut Scoped<T>, directory: &Path, configured: &Option<T>) {
    if let Some(value) = configured {
        *current = Scoped::new(directory, value.clone());
    }
}

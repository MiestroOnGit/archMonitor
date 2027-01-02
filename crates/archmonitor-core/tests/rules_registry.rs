#[path = "common/packages.rs"]
mod packages;
#[path = "common/policy.rs"]
mod policy;
#[path = "common/yaml.rs"]
mod yaml;

use archmonitor_core::{builtin_rules, ArchGraph, PolicyIndex, RuleValue};
use archmonitor_plugin_api::LanguageId;
use packages::{insert_package, package};
use policy::{evaluate, findings_for, loaded_config, policies_from_values};
use std::collections::BTreeMap;
use yaml::load_yaml;

#[test]
fn builtin_rules_registers_every_plan_rule() {
    let ids: Vec<_> = builtin_rules().iter().map(|rule| rule.id()).collect();
    assert_eq!(
        ids,
        vec![
            "min_interface_implementations",
            "max_package_width",
            "max_package_depth",
            "max_injected_dependencies",
            "package_dependency_direction",
            "no_file_cycles",
            "max_package_fan_in",
            "no_unresolved_project_imports",
            "independent_packages",
            "no_private_header_leaks",
            "no_go_blank_imports",
            "max_go_exported_types",
            "go_package_contents",
            "no_go_private_results",
            "no_base_uses_derived",
            "no_type_cycles",
            "go_interface_ownership",
            "no_package_cycles",
            "namespace_matches_folders",
            "max_package_fan_out",
            "no_internal_imports",
            "no_nested_types",
            "no_production_depends_on_test",
            "no_undeclared_dependencies",
            "no_relative_package_imports",
            "no_private_python_imports",
            "no_duplicate_rust_loads",
            "no_unreachable_files",
            "weakened_tests",
            "missed_edits",
            "protected_dependencies",
            "forbidden_dependencies",
            "no_duplicate_code",
            "no_unused_code",
            "max_types_per_package",
            "max_types_per_file",
            "max_lines_per_file",
            "max_function_lines",
            "max_nesting_depth",
            "max_cyclomatic_complexity",
        ]
    );
}

#[test]
fn disabled_or_absent_rules_emit_nothing() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "app", "app", None, &["A.java", "B.java", "C.java"]),
    );
    let policies = policies_from_values(&[]);
    assert!(evaluate(&graph, &policies).is_empty());
}

#[test]
fn severity_off_emits_nothing() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "app", "app", None, &["A.java", "B.java", "C.java"]),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  max_package_width:
    max: 1
    severity: off
"#,
    );
    assert!(findings_for(evaluate(&graph, &policies), "max_package_width").is_empty());
}

#[test]
fn per_rule_exclude_globs_skip_matching_subjects() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &java,
            "legacy",
            "legacy",
            None,
            &["A.java", "B.java", "C.java"],
        ),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  max_package_width:
    max: 1
    exclude: ["legacy/**", "legacy"]
"#,
    );
    assert!(findings_for(evaluate(&graph, &policies), "max_package_width").is_empty());
}

#[test]
fn hand_built_loaded_config_resolves_through_policy_index() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "wide", "wide", None, &["A.java", "B.java"]),
    );
    let policies = PolicyIndex::new(loaded_config({
        let mut rules = BTreeMap::new();
        rules.insert("max_package_width".into(), RuleValue::Number(1));
        rules
    }));
    let package = graph.packages.values().next().unwrap();
    let resolved = policies.for_package(package);
    assert_eq!(
        resolved.rule("max_package_width").unwrap().params.max,
        Some(1)
    );
    let findings = findings_for(evaluate(&graph, &policies), "max_package_width");
    assert_eq!(findings.len(), 1);
}

use archmonitor_core::{load_config, resolve_policy, PolicyIndex, Severity};
use archmonitor_plugin_api::LanguageId;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn load_yaml(yaml: &str) -> (TempDir, archmonitor_core::LoadedConfig) {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("archmonitor.yaml"), yaml).unwrap();
    let loaded = load_config(dir.path(), None).unwrap();
    (dir, loaded)
}

fn width(policy: &archmonitor_core::ResolvedPolicy) -> u64 {
    policy
        .rule("max_package_width")
        .and_then(|rule| rule.params.max)
        .expect("max_package_width")
}

#[test]
fn override_resolution_global_language_path_and_language_path() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
severity: warn
rules:
  max_package_width: 8
  max_types_per_package: 12
overrides:
  - languages: [typescript]
    rules:
      max_package_width: 15
      max_types_per_package: 15
  - languages: [java]
    paths: ["backend/**"]
    rules:
      max_package_width: 8
  - paths: ["frontend/src/legacy/**"]
    rules:
      max_package_width: 20
      severity: warn
  - languages: [java]
    paths: ["backend/legacy/**"]
    rules:
      max_package_width: 30
"#,
    );

    let java = resolve_policy(&loaded, &LanguageId::java(), Path::new("src/main/java"));
    assert_eq!(width(&java), 8);
    assert_eq!(
        java.rule("max_types_per_package").unwrap().params.max,
        Some(12)
    );

    let ts = resolve_policy(
        &loaded,
        &LanguageId::typescript(),
        Path::new("frontend/src/app.ts"),
    );
    assert_eq!(width(&ts), 15);
    assert_eq!(
        ts.rule("max_types_per_package").unwrap().params.max,
        Some(15)
    );

    let python = resolve_policy(&loaded, &LanguageId::python(), Path::new("pkg/mod.py"));
    assert_eq!(width(&python), 8);

    let legacy_ts = resolve_policy(
        &loaded,
        &LanguageId::typescript(),
        Path::new("frontend/src/legacy/Old.ts"),
    );
    assert_eq!(width(&legacy_ts), 20);

    let java_backend = resolve_policy(
        &loaded,
        &LanguageId::java(),
        Path::new("backend/src/Main.java"),
    );
    assert_eq!(width(&java_backend), 8);

    let java_backend_legacy = resolve_policy(
        &loaded,
        &LanguageId::java(),
        Path::new("backend/legacy/Old.java"),
    );
    assert_eq!(width(&java_backend_legacy), 30);
}

#[test]
fn later_override_of_same_specificity_wins() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
rules:
  max_package_width: 8
overrides:
  - languages: [typescript]
    rules:
      max_package_width: 15
  - languages: [typescript]
    rules:
      max_package_width: 18
"#,
    );
    let ts = resolve_policy(&loaded, &LanguageId::typescript(), Path::new("src/a.ts"));
    assert_eq!(width(&ts), 18);
}

#[test]
fn unmentioned_keys_inherit() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
rules:
  max_package_width: 8
  max_package_depth: 4
overrides:
  - languages: [typescript]
    rules:
      max_package_width: 15
"#,
    );
    let ts = resolve_policy(&loaded, &LanguageId::typescript(), Path::new("src/a.ts"));
    assert_eq!(width(&ts), 15);
    assert_eq!(ts.rule("max_package_depth").unwrap().params.max, Some(4));
}

#[test]
fn severity_inherits_from_top_level_unless_overridden() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
severity: warn
rules:
  max_package_width:
    max: 8
    severity: error
  max_package_depth: 8
overrides:
  - paths: ["frontend/src/legacy/**"]
    rules:
      max_package_width: 20
      severity: warn
"#,
    );

    let java = resolve_policy(&loaded, &LanguageId::java(), Path::new("src/Main.java"));
    assert_eq!(
        java.rule("max_package_width").unwrap().severity,
        Severity::Error
    );
    assert_eq!(
        java.rule("max_package_depth").unwrap().severity,
        Severity::Warn
    );

    let legacy = resolve_policy(
        &loaded,
        &LanguageId::typescript(),
        Path::new("frontend/src/legacy/Old.ts"),
    );
    assert_eq!(
        legacy.rule("max_package_width").unwrap().severity,
        Severity::Warn
    );
    assert_eq!(
        legacy.rule("max_package_depth").unwrap().severity,
        Severity::Warn
    );
}

#[test]
fn a_severity_does_not_turn_a_rule_on() {
    for off in [
        "false",
        "{max: 8, enabled: false}",
        "{max: 8, severity: off}",
    ] {
        let (_dir, loaded) = load_yaml(&format!(
            "rules: {{max_package_width: {off}}}
overrides:
  - {{paths: [legacy], severity: error}}
  - {{languages: [java], paths: [legacy/app], rules: {{max_package_width: 9}}}}
"
        ));
        let rule = |path: &str| {
            let policy = resolve_policy(&loaded, &LanguageId::java(), Path::new(path));
            policy.rule("max_package_width").unwrap().clone()
        };
        assert!(!rule("src").enabled, "{off}");
        assert!(!rule("legacy/db").enabled, "{off}");
        // Only an entry of the rule turns it on again.
        let named = rule("legacy/app");
        assert!(named.enabled, "{off}");
        assert_eq!(named.severity, Severity::Error, "{off}");
        assert_eq!(named.params.max, Some(9), "{off}");
    }
}

#[test]
fn a_severity_changes_rules_that_are_on() {
    let (_dir, loaded) = load_yaml(
        "severity: off
rules:
  max_package_width: 8
  max_package_depth: {max: 8, severity: error}
overrides:
  - {paths: [legacy], severity: warn}
",
    );
    let policy = |path: &str| resolve_policy(&loaded, &LanguageId::java(), Path::new(path));
    assert!(!policy("src").rule("max_package_width").unwrap().enabled);
    assert!(policy("src").rule("max_package_depth").unwrap().enabled);
    for id in ["max_package_width", "max_package_depth"] {
        let legacy = policy("legacy");
        let rule = legacy.rule(id).unwrap();
        assert!(rule.enabled, "{id}");
        assert_eq!(rule.severity, Severity::Warn, "{id}");
    }
}

#[test]
fn enabled_rules_receive_default_numeric_thresholds() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
rules:
  max_package_width: true
  max_package_depth: true
  max_injected_dependencies: true
  min_interface_implementations: true
  no_package_cycles: true
"#,
    );
    let policy = resolve_policy(&loaded, &LanguageId::java(), Path::new("src/Main.java"));
    assert_eq!(
        policy.rule("max_package_width").unwrap().params.max,
        Some(20)
    );
    assert_eq!(
        policy.rule("max_package_depth").unwrap().params.max,
        Some(8)
    );
    assert_eq!(
        policy.rule("max_injected_dependencies").unwrap().params.max,
        Some(8)
    );
    assert_eq!(
        policy
            .rule("min_interface_implementations")
            .unwrap()
            .params
            .min,
        Some(1)
    );
    assert!(policy.rule("no_package_cycles").unwrap().enabled);
    assert!(!policy.rule("no_nested_types").unwrap().enabled);
}

#[test]
fn absent_rules_stay_off() {
    let (_dir, loaded) = load_yaml("version: 1\nrules:\n  no_package_cycles: true\n");
    let policy = resolve_policy(&loaded, &LanguageId::rust(), Path::new("src/lib.rs"));
    assert!(policy.rule("no_package_cycles").unwrap().enabled);
    assert!(!policy.rule("max_package_width").unwrap().enabled);
}

#[test]
fn max_lines_per_file_skip_comments_defaults_on_and_can_be_disabled() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
rules:
  max_lines_per_file: 400
"#,
    );
    let policy = resolve_policy(&loaded, &LanguageId::rust(), Path::new("src/lib.rs"));
    assert!(
        policy
            .rule("max_lines_per_file")
            .unwrap()
            .params
            .skip_comments
    );

    let (_dir, loaded) = load_yaml(
        r#"
version: 1
rules:
  max_lines_per_file:
    max: 400
    skip_comments: false
"#,
    );
    let policy = resolve_policy(&loaded, &LanguageId::rust(), Path::new("src/lib.rs"));
    assert!(
        !policy
            .rule("max_lines_per_file")
            .unwrap()
            .params
            .skip_comments
    );
}

#[test]
fn policy_index_resolves_language_and_path() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
rules:
  max_package_width: 8
overrides:
  - languages: [typescript]
    rules:
      max_package_width: 15
"#,
    );
    let index = PolicyIndex::new(loaded);
    let ts = index.for_language_path(&LanguageId::typescript(), Path::new("src/a.ts"));
    assert_eq!(width(&ts), 15);
}

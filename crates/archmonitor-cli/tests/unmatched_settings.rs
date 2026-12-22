//! Settings that match nothing are named in the report.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// Notes of a check where `src/api` depends on `src/db`.
fn notes(rules: &str) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    for (path, contents) in [
        ("archmonitor.yaml", rules),
        ("src/api/__init__.py", ""),
        ("src/api/views.py", "import src.db.store\n"),
        ("src/db/__init__.py", ""),
        ("src/db/store.py", "x = 1\n"),
    ] {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let notes = report["notes"].as_array().unwrap();
    notes
        .iter()
        .map(|note| note.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn settings_that_match_nothing_are_noted() {
    let found = notes(
        r#"
rules:
  package_dependency_direction: {layers: [bd, api], may_depend_on: {ui: [db]}}
  forbidden_dependencies:
    forbidden: [{from: src/api, to: src/database}]
overrides:
  - paths: [src/models]
    rules: {max_package_width: 3}
"#,
    );
    assert_eq!(
        found,
        [
            "'src/models' in overrides[0].paths matches no file",
            "'src/database' in rules.forbidden_dependencies matches no package",
            "'bd' in rules.package_dependency_direction matches no package",
            "'ui' in rules.package_dependency_direction matches no package",
        ]
    );
}

#[test]
fn configs_that_check_nothing_are_noted() {
    let nothing = "the config enables no rule; nothing was checked";
    assert_eq!(notes(""), [nothing]);
    assert_eq!(notes("rules: {no_package_cycles: false}"), [nothing]);
    assert_eq!(
        notes("rules: {forbidden_dependencies: true}"),
        ["forbidden_dependencies names no pair; it checks nothing"]
    );
}

#[test]
fn settings_that_match_are_not_noted() {
    let found = notes(
        r#"
rules:
  package_dependency_direction: {layers: [api, db]}
  forbidden_dependencies: {forbidden: [{from: "**/db", to: "**/api"}]}
overrides:
  - paths: [src/db/store.py]
    rules: {max_package_width: 3}
"#,
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn test_paths_that_match_no_file_are_noted() {
    let check = |globs: &str| {
        notes(&format!(
            "rules:\n  no_production_depends_on_test:\n    test_paths: [{globs}]\n"
        ))
    };
    assert_eq!(
        check("qa"),
        ["rules.no_production_depends_on_test.test_paths matches no file"]
    );
    for matching in ["src/db", "src/db/", "./src/db/**", "/src/db"] {
        assert!(check(matching).is_empty(), "{matching}");
    }
}

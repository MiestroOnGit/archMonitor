use archmonitor_core::{
    discover_files, load_config, CheckFacade, CheckOptions, OutputFormat, RuleValue,
};
use std::fs;
use tempfile::TempDir;

fn project(name: &str, config: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join(name), config).unwrap();
    dir
}

fn yaml_error(config: &str) -> String {
    let dir = project("archmonitor.yaml", config);
    load_config(dir.path(), None)
        .expect_err("config should be rejected")
        .to_string()
}

#[track_caller]
fn assert_error(config: &str, expected: &str) {
    let message = yaml_error(config);
    assert!(message.contains(expected), "{message}");
}

#[test]
fn misspelled_rule_is_rejected_with_a_suggestion() {
    assert_error(
        "rules:\n  no_package_cycle: true\n",
        "unknown rule 'no_package_cycle' in rules; did you mean 'no_package_cycles'?",
    );
    assert_error(
        "rules:\n  something_else_entirely: true\n",
        "run `archmonitor rules`",
    );
}

#[test]
fn misspelled_fields_are_rejected_by_name() {
    assert_error("root: [src]\n", "unknown field `root`");
    assert_error(
        "rules:\n  max_lines_per_file:\n    maximum: 1\n",
        "unknown field `maximum`",
    );
    assert_error(
        "rules:\n  forbidden_dependencies:\n    forbidden:\n      - {from: a, too: b}\n",
        "unknown field `too`",
    );
    assert_error(
        "encapsulation:\n  internal: [impl]\n",
        "unknown field `internal`",
    );
}

#[test]
fn overrides_get_the_same_checks() {
    assert_error(
        "overrides:\n  - language: [java]\n",
        "unknown field `language`",
    );
    assert_error(
        "overrides:\n  - languages: [java]\n    rules:\n      max_package_widht: 3\n",
        "unknown rule 'max_package_widht' in overrides[0].rules; did you mean 'max_package_width'?",
    );
    assert_error(
        "overrides:\n  - rules:\n      max_package_width: error\n",
        "cannot be a severity string",
    );
}

#[test]
fn settings_a_rule_does_not_read_are_rejected() {
    assert_error(
        "rules:\n  max_lines_per_file:\n    min: 1\n",
        "rules.max_lines_per_file does not use 'min'",
    );
    assert_error(
        "rules:\n  no_package_cycles: 3\n",
        "takes true or a table, not a number",
    );
    assert_error("rules:\n  max_package_width: -1\n", "must not be negative");
}

#[test]
fn globs_inside_rules_must_compile() {
    assert_error(
        "rules:\n  no_package_cycles:\n    exclude: [\"src/{a\"]\n",
        "invalid glob 'src/{a' in rules.no_package_cycles.exclude",
    );
    assert_error(
        "rules:\n  forbidden_dependencies:\n    forbidden:\n      - {from: \"[\", to: b}\n",
        "invalid glob '[' in rules.forbidden_dependencies.forbidden",
    );
}

#[test]
fn test_paths_need_a_rule_that_reads_them_and_a_glob() {
    assert_error(
        "rules:\n  no_package_cycles:\n    test_paths: [\"qa/**\"]\n",
        "rules.no_package_cycles does not use 'test_paths'",
    );
    assert_error(
        "rules:\n  no_production_depends_on_test:\n    test_paths: []\n",
        "rules.no_production_depends_on_test.test_paths needs at least one glob",
    );
    assert_error(
        "rules:\n  no_production_depends_on_test:\n    test_paths: [\"qa/{a\"]\n",
        "invalid glob 'qa/{a' in rules.no_production_depends_on_test.test_paths",
    );
}

#[test]
fn repeated_keys_are_rejected() {
    assert_error(
        "rules:\n  max_package_width: 1\n  max_package_width: 9\n",
        "duplicate key `max_package_width`",
    );
    assert_error(
        "overrides:\n  - rules:\n      no_package_cycles: true\n      no_package_cycles: false\n",
        "duplicate key `no_package_cycles`",
    );
    assert_error(
        "rules:\n  package_dependency_direction:\n    may_depend_on: {api: [db], api: [ui]}\n",
        "duplicate key `api`",
    );
    assert_error(
        "encapsulation:\n  public_entries: {rust: [lib.rs], rust: [api.rs]}\n",
        "duplicate key `rust`",
    );
}

#[test]
fn a_section_without_entries_is_empty() {
    let dir = project("archmonitor.yaml", "rules:\n  # no_package_cycles: true\n");
    assert!(load_config(dir.path(), None).unwrap().raw.rules.is_empty());
}

#[test]
fn toml_gets_the_same_checks() {
    let dir = project(
        "archmonitor.toml",
        "version = 1\n[rules]\nno_package_cycle = true\n",
    );
    let message = load_config(dir.path(), None).unwrap_err().to_string();
    assert!(message.contains("did you mean 'no_package_cycles'?"));
}

#[test]
fn missing_root_is_an_error() {
    let dir = project("archmonitor.yaml", "roots: [srcc]\n");
    let config = load_config(dir.path(), None).unwrap();
    let message = discover_files(dir.path(), &config, &[])
        .unwrap_err()
        .to_string();
    assert!(message.contains("source root 'srcc'"), "{message}");
}

#[test]
fn check_notes_when_nothing_was_checked() {
    let dir = project(
        "archmonitor.yaml",
        "overrides:\n  - languages: [cobol]\n    rules:\n      max_package_width: 3\n",
    );
    let report = CheckFacade::new(Vec::new())
        .check(&CheckOptions {
            project_root: dir.path().to_path_buf(),
            config_path: None,
            format: OutputFormat::Text,
            scip_indexes: Vec::new(),
        })
        .unwrap();
    let notes = report.notes.join("\n");
    assert!(notes.contains("nothing was checked"), "{notes}");
    assert!(notes.contains("language 'cobol'"), "{notes}");
}

#[test]
fn forbidden_pairs_need_exactly_one_target() {
    for pair in ["{from: a}", "{from: a, to: b, external: c}"] {
        assert_error(
            &format!("rules:\n  forbidden_dependencies:\n    forbidden:\n      - {pair}\n"),
            "need either 'to' or 'external'",
        );
    }
}

/// `src/api` may not depend on `src/db`, however the config writes the paths.
#[test]
fn paths_may_start_with_a_dot_and_end_with_a_slash() {
    for (from, to) in [
        ("src/api", "src/db"),
        ("src/api/", "src/db/"),
        ("./src/api", "./src/db"),
        ("/src/api", "/src/db"),
    ] {
        let config = format!(
            "exclude: [\"./gen/\"]\nrules:\n  package_dependency_direction:\n    layers: [{to}, {from}]\n  forbidden_dependencies:\n    exclude: [{from}]\n    forbidden:\n      - {{from: {from}, to: {to}}}\noverrides:\n  - paths: [{from}]\n",
        );
        let dir = project("archmonitor.yaml", &config);
        let loaded = load_config(dir.path(), None).unwrap();
        assert_eq!(loaded.exclude_patterns, ["gen"]);
        assert_eq!(loaded.raw.overrides[0].paths, ["src/api"]);
        let RuleValue::Table(direction) = &loaded.raw.rules["package_dependency_direction"] else {
            panic!("a table");
        };
        assert_eq!(direction.layers.as_deref().unwrap(), ["src/db", "src/api"]);
        let RuleValue::Table(forbidden) = &loaded.raw.rules["forbidden_dependencies"] else {
            panic!("a table");
        };
        assert_eq!(forbidden.exclude.as_deref().unwrap(), ["src/api"]);
        let pair = &forbidden.forbidden.as_ref().unwrap()[0];
        assert_eq!(pair.from, "src/api");
        assert_eq!(pair.to.as_deref(), Some("src/db"));
    }
}

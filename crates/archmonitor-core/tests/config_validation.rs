use archmonitor_core::load_config;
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

//! The commands behave the same with every config format.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

const YAML: &str = r#"
roots: [src]
severity: error
exclude: ["**/generated/**"]
rules:
  max_lines_per_file: {max: 2, skip_comments: false}
  forbidden_dependencies:
    forbidden:
      - {from: "**/api", to: "**/db"}
overrides:
  - languages: [python]
    paths: ["src/db/**"]
    severity: warn
    rules:
      max_lines_per_file: 1
"#;

const TOML: &str = r#"
roots = ["src"]
severity = "error"
exclude = ["**/generated/**"]

[rules]
max_lines_per_file = { max = 2, skip_comments = false }

[[rules.forbidden_dependencies.forbidden]]
from = "**/api"
to = "**/db"

[[overrides]]
languages = ["python"]
paths = ["src/db/**"]
severity = "warn"
rules = { max_lines_per_file = 1 }
"#;

/// Run every command that reads the config, below the project root.
fn outputs(config_name: &str, config: &str) -> Vec<(Option<i32>, String)> {
    let dir = TempDir::new().unwrap();
    let write = |relative: &str, contents: &str| {
        let path = dir.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    write(config_name, config);
    write("src/api/__init__.py", "");
    write("src/api/views.py", "# one\nimport src.db.store\nx = 1\n");
    write("src/db/__init__.py", "");
    write("src/db/store.py", "x = 1\ny = 2\n");
    write("src/generated/big.py", "x = 1\ny = 2\nz = 3\n");
    let commands: [&[&str]; 5] = [
        &["check", "--format", "json"],
        &["check", "--format", "sarif"],
        &["graph"],
        &["baseline"],
        &["check"],
    ];
    commands
        .iter()
        .map(|args| {
            let mut command = cargo_bin_cmd!("archmonitor");
            let output = command
                .current_dir(dir.path().join("src/api"))
                .args(*args)
                .output()
                .unwrap();
            let text = if *args == ["baseline"] {
                // The command prints the path of this temporary directory.
                fs::read_to_string(dir.path().join("archmonitor.baseline.json")).unwrap()
            } else {
                String::from_utf8(output.stdout).unwrap()
            };
            (output.status.code(), text)
        })
        .collect()
}

#[test]
fn yaml_and_toml_give_the_same_results() {
    let yaml = outputs("archmonitor.yaml", YAML);
    let toml = outputs("archmonitor.toml", TOML);
    assert_eq!(yaml, toml);

    let (code, report) = &yaml[0];
    assert_eq!(*code, Some(1), "{report}");
    for expected in [
        "\"max_lines_per_file\"",
        "\"forbidden_dependencies\"",
        "\"warn\"",
    ] {
        assert!(report.contains(expected), "{expected} in {report}");
    }
    assert!(!report.contains("generated"), "{report}");
}

#[test]
fn init_writes_a_toml_config_that_check_reads() {
    let dir = TempDir::new().unwrap();
    let run = |args: &[&str]| {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(dir.path()).args(args).assert()
    };
    run(&["init", "--format", "toml"]).success();
    assert!(dir.path().join("archmonitor.toml").exists());
    assert!(!dir.path().join("archmonitor.yaml").exists());
    run(&["check"]).success();
    run(&["init"]).failure();
}

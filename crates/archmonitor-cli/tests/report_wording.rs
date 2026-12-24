//! What a report and its notes say.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

fn project(files: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new().unwrap();
    for (path, contents) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    dir
}

fn run(dir: &TempDir, args: &[&str]) -> String {
    run_in(dir, "", args)
}

/// Run in a directory of the project.
fn run_in(dir: &TempDir, directory: &str, args: &[&str]) -> String {
    let mut command = cargo_bin_cmd!("archmonitor");
    let directory = dir.path().join(directory);
    let output = command.current_dir(directory).args(args).output().unwrap();
    String::from_utf8(output.stdout).unwrap()
}

const FUNCTION: (&str, &str) = ("src/a.py", "def handle():\n    return 1\n");

#[test]
fn a_function_is_not_called_a_type() {
    let dir = project(&[
        ("archmonitor.yaml", "rules: {max_function_lines: 1}\n"),
        FUNCTION,
    ]);
    let text = run(&dir, &["check"]);
    assert!(
        text.starts_with("warn max_function_lines src/a.py:1 function handle has 2 line(s)"),
        "{text}"
    );
}

#[test]
fn a_baseline_of_an_earlier_version_still_accepts() {
    let baseline = r#"{"version": 1, "findings": [
        {"rule": "max_function_lines", "file": "src/a.py", "type": "handle", "message": "function handle has # line(s); maximum is #", "count": 1},
        {"rule": "max_package_depth", "package": "src", "message": "package src has nesting depth # from its source root; maximum is #", "count": 1}
    ]}"#;
    let dir = project(&[
        (
            "archmonitor.yaml",
            "rules: {max_function_lines: 1, max_package_depth: 0}\n",
        ),
        ("archmonitor.baseline.json", baseline),
        FUNCTION,
    ]);
    let text = run(&dir, &["check"]);
    assert!(text.contains("0 error(s), 0 warning(s)"), "{text}");
    assert!(!text.contains("no longer occur"), "{text}");
}

#[test]
fn rules_that_a_severity_turns_off_get_a_note() {
    let note = "the config enables no rule";
    let has_note = |config: &str| {
        let dir = project(&[("archmonitor.yaml", config), FUNCTION]);
        run(&dir, &["check"]).contains(note)
    };
    let rules = "severity: off\nrules: {max_function_lines: 1}\n";
    assert!(has_note(rules));
    assert!(!has_note(
        "severity: off\nrules: {max_function_lines: {max: 1, severity: warn}}\n"
    ));
    assert!(!has_note(&format!(
        "{rules}overrides: [{{paths: ['src/**'], severity: warn}}]\n"
    )));
    // One entry gives the rule a severity, and another one turns it on.
    assert!(!has_note(
        "severity: off
rules: {max_function_lines: {enabled: false, severity: warn}}
overrides: [{paths: ['src/**'], rules: {max_function_lines: 1}}]
"
    ));
}

/// A rule is off through `false`, `enabled: false`, or a severity of its own.
#[test]
fn a_rule_that_is_off_stays_off_under_another_severity() {
    let note = "note the config enables no rule; nothing was checked\n";
    let finding = "error max_function_lines src/a.py:1 ";
    for off in ["false", "{enabled: false}", "{max: 1, severity: off}"] {
        let rules = format!("rules: {{max_function_lines: {off}}}\n");
        let in_override = |settings: &str| {
            let config = format!("{rules}overrides: [{{paths: ['src/**'], {settings}}}]\n");
            run(
                &project(&[("archmonitor.yaml", &config), FUNCTION]),
                &["check"],
            )
        };
        let nested = [
            ("archmonitor.yaml", rules.as_str()),
            ("src/archmonitor.yaml", "severity: error\n"),
            FUNCTION,
        ];
        for text in [
            in_override("severity: error"),
            run(&project(&nested), &["check"]),
        ] {
            assert!(text.starts_with(note), "{off}: {text}");
            assert!(text.contains("0 error(s), 0 warning(s)"), "{off}: {text}");
        }
        // An entry of the rule turns it on again.
        let text = in_override("severity: error, rules: {max_function_lines: 1}");
        assert!(text.starts_with(finding), "{off}: {text}");
    }
}

#[test]
fn a_named_config_needs_no_note_about_another() {
    let dir = project(&[
        ("strict.yaml", "rules: {max_function_lines: 9}\n"),
        ("archmonitor.toml", "[rules]\nmax_function_lines = 9\n"),
        FUNCTION,
    ]);
    assert!(!run(&dir, &["check", "--config", "strict.yaml"]).contains("ignored TOML"));
}

#[test]
fn a_found_config_names_the_toml_config_that_it_hides() {
    let dir = project(&[
        ("archmonitor.yaml", "rules: {max_function_lines: 1}\n"),
        ("archmonitor.toml", "[rules]\nmax_function_lines = 9\n"),
        FUNCTION,
    ]);
    let note = "note ignored TOML config ";
    let toml = "archmonitor.toml because YAML is present\n";
    for directory in ["", "src"] {
        let text = run_in(&dir, directory, &["check"]);
        assert!(text.contains(note) && text.contains(toml), "{text}");
        assert!(text.contains("warn max_function_lines src/a.py"), "{text}");
    }
    assert!(!run(&dir, &["check", "--config", "archmonitor.yaml"]).contains(note));
}

#[test]
fn the_baseline_lies_beside_a_found_config() {
    let dir = project(&[
        ("archmonitor.yaml", "rules: {max_function_lines: 1}\n"),
        FUNCTION,
    ]);
    let text = run_in(&dir, "src", &["baseline"]);
    assert!(text.starts_with("Wrote 1 finding(s) to "), "{text}");
    assert!(dir.path().join("archmonitor.baseline.json").is_file());
    for directory in ["", "src"] {
        let text = run_in(&dir, directory, &["check"]);
        assert!(text.contains("1 in the baseline"), "{text}");
    }
}

#[test]
fn init_names_only_files_that_it_writes() {
    let dir = project(&[
        ("archmonitor.exclude", "mine/**\n"),
        ("archmonitor.gradle", "// mine\n"),
        ("build.gradle", "apply from: 'archmonitor.gradle'\n"),
        ("CMakeLists.txt", "project(a)\n"),
    ]);
    let text = run(&dir, &["init"]);
    let wrote = |name: &str| {
        text.lines()
            .any(|line| line.starts_with("Wrote ") && line.ends_with(name))
    };
    for name in [
        "archmonitor.yaml",
        "ArchMonitor.cmake",
        "archmonitor_run.cmake",
        "CMakeLists.txt",
    ] {
        assert!(wrote(name), "{name}: {text}");
    }
    for name in ["archmonitor.exclude", "archmonitor.gradle", "build.gradle"] {
        assert!(!wrote(name), "{name}: {text}");
    }
}

#[test]
fn a_shared_com_does_not_make_a_java_library_part_of_the_project() {
    let source = "package com.shop;\nimport com.google.common.collect.Lists;\nimport com.shop.missing.X;\nclass A {}\n";
    let dir = project(&[
        ("archmonitor.yaml", "rules: {no_package_cycles: true}\n"),
        ("com/shop/A.java", source),
    ]);
    let text = run(&dir, &["check", "--verbose"]);
    assert!(
        text.contains("com.google.common.collect.Lists (external)"),
        "{text}"
    );
    assert!(text.contains("com.shop.missing.X (unresolved)"), "{text}");
}

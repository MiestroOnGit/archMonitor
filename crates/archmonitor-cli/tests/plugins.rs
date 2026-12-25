#![cfg(unix)]

#[path = "plugins/concurrency.rs"]
mod concurrency;
#[path = "plugins/discovery.rs"]
mod discovery;
#[path = "plugins/harness.rs"]
mod harness;
#[path = "plugins/pipes.rs"]
mod pipes;
#[path = "plugins/time_limits.rs"]
mod time_limits;

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use tempfile::TempDir;

const ANSWER: &str = r#"{"protocol_version":1,"file_extensions":["demo"],"facts":{"language":"demo","packages":[],"types":[],"edges":[],"implementations":[],"injections":[],"unresolved":[],"diagnostics":[]}}"#;

/// A command that finds `archmonitor-plugin-demo` with this shell body on `PATH`.
fn with_plugin(dir: &TempDir, body: &str) -> assert_cmd::Command {
    let plugin = dir.path().join("archmonitor-plugin-demo");
    fs::write(&plugin, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&plugin, fs::Permissions::from_mode(0o755)).unwrap();
    let mut entries = vec![dir.path().to_path_buf()];
    if let Some(existing) = std::env::var_os("PATH") {
        entries.extend(std::env::split_paths(&existing));
    }
    let mut command = cargo_bin_cmd!("archmonitor");
    command
        .current_dir(dir.path())
        .env("PATH", std::env::join_paths(entries).unwrap());
    command
}

#[test]
fn languages_loads_external_plugin_from_path() {
    let dir = TempDir::new().unwrap();
    with_plugin(&dir, &format!("cat >/dev/null\nprintf '%s\\n' '{ANSWER}'"))
        .arg("languages")
        .assert()
        .success()
        .stdout(predicates::str::contains("demo\tdemo\tplugin "));
}

#[test]
fn a_plugin_does_not_say_which_files_of_other_languages_are_tests() {
    let dir = TempDir::new().unwrap();
    let answer = ANSWER.replace(
        "\"diagnostics\":[]",
        "\"diagnostics\":[],\"test_files\":[\"src/a.py\"]",
    );
    let config = "version: 1\nseverity: error\nrules:\n  no_duplicate_code: { min_tokens: 25 }\n";
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    fs::create_dir(dir.path().join("src")).unwrap();
    let code: String = (0..9).map(|n| format!("x{n} = f{n}(y{n})\n")).collect();
    for file in ["src/a.py", "src/b.py", "src/c.demo"] {
        fs::write(dir.path().join(file), &code).unwrap();
    }
    with_plugin(&dir, &format!("cat >/dev/null\nprintf '%s\\n' '{answer}'"))
        .arg("check")
        .assert()
        .code(1)
        .stdout(predicates::str::contains("no_duplicate_code src/a.py:1"));
}

#[test]
fn languages_marks_a_plugin_that_fails() {
    let dir = TempDir::new().unwrap();
    with_plugin(&dir, "echo 'no runtime' >&2; exit 3")
        .arg("languages")
        .assert()
        .success()
        .stdout(predicates::str::contains("broken plugin "))
        .stdout(predicates::str::contains("no runtime"));
}

#[test]
fn check_warns_about_a_plugin_that_fails() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("archmonitor.yaml"), "version: 1\n").unwrap();
    with_plugin(&dir, "exit 3")
        .arg("check")
        .assert()
        .success()
        .stderr(predicates::str::contains("skipping external plugin"));
}

#[test]
fn large_requests_and_early_output_do_not_deadlock() {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("archmonitor.yaml"), "version: 1\n").unwrap();
    fs::write(dir.path().join("big.demo"), "x".repeat(400_000)).unwrap();
    // Fill the stderr pipe before reading any input.
    let body = format!(
        "head -c 200000 /dev/zero | tr '\\0' x >&2\ncat >/dev/null\nprintf '%s\\n' '{ANSWER}'"
    );
    with_plugin(&dir, &body)
        .arg("check")
        .timeout(std::time::Duration::from_secs(20))
        .assert()
        .success();
}

#[test]
fn a_plugin_cannot_take_the_id_of_a_builtin_language() {
    let dir = TempDir::new().unwrap();
    let answer = ANSWER.replace("\"language\":\"demo\"", "\"language\":\"java\"");
    with_plugin(&dir, &format!("cat >/dev/null\nprintf '%s\\n' '{answer}'"))
        .arg("languages")
        .assert()
        .success()
        .stdout(predicates::str::contains("broken plugin "))
        .stdout(predicates::str::contains("'java', which is taken"));
}

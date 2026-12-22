//! What happens when standard output cannot be written.

#![cfg(target_os = "linux")]

use assert_cmd::cargo::cargo_bin;
use std::fs;
use std::process::{Command, Stdio};
use tempfile::TempDir;

/// Exit code and standard error of a check that writes its report to `stdout`.
fn check_into(stdout: Stdio) -> (Option<i32>, String) {
    let dir = TempDir::new().unwrap();
    let config = "rules: {max_lines_per_file: {max: 1, severity: error}}\n";
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    fs::write(dir.path().join("a.py"), "x = 1\ny = 2\n").unwrap();
    let output = Command::new(cargo_bin!("archmonitor"))
        .arg("check")
        .current_dir(dir.path())
        .stdout(stdout)
        .output()
        .unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    (output.status.code(), stderr)
}

#[test]
fn a_full_disk_is_an_error() {
    let full = fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .unwrap();
    let (code, stderr) = check_into(full.into());
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("failed to write to standard output"));
}

#[test]
fn a_closed_pipe_keeps_the_result_of_the_check() {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let (code, stderr) = check_into(writer.into());
    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

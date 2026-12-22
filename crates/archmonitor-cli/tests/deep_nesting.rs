//! Generated code nests deeper than people write.

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

const DEPTH: usize = 6000;

/// Check a project of `files`, each of which nests `DEPTH` levels deep.
fn check(files: &[(&str, String)]) -> assert_cmd::assert::Assert {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("archmonitor.yaml"),
        "rules: {max_function_lines: 80}\n",
    )
    .unwrap();
    for (name, contents) in files {
        fs::write(dir.path().join(name), contents).unwrap();
    }
    cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .arg("check")
        .assert()
}

#[test]
fn a_long_call_chain_is_read() {
    let chain = format!("package a\nfun f(x: X) = x{}\n", ".b(1)".repeat(DEPTH));
    check(&[("a.kt", chain)])
        .success()
        .stdout(contains("in 1 file(s)"));
}

/// One file is read on the calling thread, several files on worker threads.
#[test]
fn worker_threads_read_deeply_nested_files() {
    let branches: Vec<String> = (0..DEPTH)
        .map(|case| format!("if (x == {case}) return {case};"))
        .collect();
    let body = branches.join(" else ");
    let sum = vec!["1"; DEPTH].join(" + ");
    check(&[
        ("a.c", format!("int f(int x) {{ {body} return 0; }}\n")),
        ("b.js", format!("function f(x) {{ {body} return 0; }}\n")),
        ("c.js", "export const a = 1;\n".to_string()),
        ("d.rs", format!("fn f() -> u32 {{ {sum} }}\n")),
        ("e.rs", "fn g() {}\n".to_string()),
        ("f.c", "int b;\n".to_string()),
    ])
    .success()
    .stdout(contains("in 6 file(s)"));
}

/// `ulimit -v` leaves room for the check but not for 64 more threads.
#[cfg(target_os = "linux")]
#[test]
fn the_check_runs_when_threads_cannot_be_created() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("archmonitor.yaml"),
        "rules: {max_lines_per_file: 9}\n",
    )
    .unwrap();
    for name in ["a.py", "b.py", "c.py"] {
        fs::write(dir.path().join(name), "x = 1\n").unwrap();
    }
    let output = std::process::Command::new("sh")
        .args(["-c", "ulimit -v 1000000; exec \"$0\" check"])
        .arg(assert_cmd::cargo::cargo_bin!("archmonitor"))
        .env("RAYON_NUM_THREADS", "64")
        .current_dir(dir.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{output:?}",
        output = output.status
    );
    assert!(stdout.contains("in 3 file(s)"), "{stdout}");
}

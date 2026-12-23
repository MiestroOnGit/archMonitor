//! Kotlin that the grammar reads only after a rewrite, and code that the rewrite
//! used to damage.

use assert_cmd::cargo::cargo_bin_cmd;
use std::fs;
use tempfile::TempDir;

/// The messages of a check of these Kotlin files. No file may have a syntax
/// error.
fn findings(rules: &str, files: &[(&str, &str)]) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let config = format!("rules: {{{rules}}}\n");
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config.as_str())]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let output = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect(&stderr);
    let diagnostics = report["diagnostics"].as_array().unwrap();
    assert_eq!(diagnostics.len(), 0, "{diagnostics:#?}");
    let findings = report["findings"].as_array().unwrap().iter();
    let message = |item: &serde_json::Value| item["message"].as_str().unwrap().to_string();
    findings.map(message).collect()
}

#[test]
fn text_outside_ascii_before_an_arrow_is_read() {
    let comment = "package p\n\n/*\nTabelle der Zustände:\n    offen if geprüft\n    größe if maß-> klein\n*/\nclass A {\n    fun f() = 1\n}\n";
    let guard = "package p\n\nclass B(val größe: Boolean) {\n    fun f(x: Any) = when (x) {\n        is Int if größe-> 1\n        else -> 2\n    }\n}\n";
    let files = [("src/p/A.kt", comment), ("src/p/B.kt", guard)];
    let found = findings("max_types_per_package: 1", &files);
    assert_eq!(found.len(), 1, "{found:#?}");
    assert!(found[0].contains("contains 2 type(s)"), "{found:#?}");
}

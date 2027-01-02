use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn check(rules: &str, files: &[(&str, &str)], code: i32) -> Value {
    let dir = TempDir::new().unwrap();
    let config = format!("severity: error\nrules:\n  {rules}\n");
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config.as_str())]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let out = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json"])
        .assert()
        .code(code);
    if code == 2 {
        return Value::Null;
    }
    serde_json::from_slice(&out.get_output().stdout).unwrap()
}

#[test]
fn new_consumers_must_be_listed() {
    let rule="protected_dependencies: {targets: [{to: db, allow: [adapter]}, {external: orm, allow: [adapter]}]}";
    let mut files = [
        ("new/file.ts", "import '../db/client'; import 'orm/client';"),
        ("db/client.ts", "export {};"),
        ("tests/a.ts", "import 'orm';"),
    ];
    let report = check(rule, &files, 1);
    assert_eq!(report["findings"].as_array().unwrap().len(), 2);
    files[0].0 = "adapter/file.ts";
    check(rule, &files, 0);
    files[0] = (
        "adapter/child/file.ts",
        "import '../../db/client'; import 'orm/client';",
    );
    check(rule, &files, 1);
    check(
        &rule.replace("allow:", "include_children: true, allow:"),
        &files,
        0,
    );
    check(
        "protected_dependencies: {targets: [{allow: [db]}]}",
        &files,
        2,
    );
}
#[test]
fn qualified_library_uses_are_protected() {
    check(
        "protected_dependencies: {targets: [{external: vendor.sdk, allow: [adapter]}]}",
        &[("J.java", "package domain; class J { vendor.sdk.Client c; }")],
        1,
    );
}

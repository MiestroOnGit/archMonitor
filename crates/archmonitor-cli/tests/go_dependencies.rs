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
fn linkname_reaches_the_remote_package_without_an_import() {
    let rule = "forbidden_dependencies: {forbidden: [{from: app, to: db}]}";
    let mut files=[("go.mod","module shop.example/app\n"),("db/db.go","package db\nfunc load() {}\n"),("app/app.go","package app\nimport _ \"unsafe\"\n//go:linkname fetch shop.example/app/db.load\nfunc fetch()\n")];
    let result = check(rule, &files, 1);
    assert_eq!(result["findings"][0]["line"], 3);
    files[2].1="package app\n//go:linkname fetch\nfunc fetch(){}\nvar s = \"//go:linkname fetch shop.example/app/db.load\"\n";
    check(rule, &files, 0);
}

#[test]
fn only_main_can_import_for_effect() {
    let rule = "no_go_blank_imports: true";
    let file = "package server\nimport _ \"net/http/pprof\"\n";
    let hit = check(rule, &[("cmd/main.go", file)], 1);
    assert_eq!(hit["findings"][0]["line"], 2);
    check(
        rule,
        &[
            ("server_test.go", file),
            ("cmd/run.go", "package main\nimport _ \"net/http/pprof\"\n"),
        ],
        0,
    );
}

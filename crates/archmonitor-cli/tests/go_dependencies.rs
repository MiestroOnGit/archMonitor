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

#[test]
fn exported_types_include_aliases_but_ignore_local_and_test_types() {
    let rule = "max_go_exported_types: 1";
    let files = [
        (
            "a.go",
            "package api\ntype État int\ntype helper struct{}\nfunc run(){type Local int}\n",
        ),
        ("b.go", "package api\ntype Name = string\n"),
        ("c_test.go", "package api\ntype Fixture int\n"),
    ];
    let report = check(rule, &files, 1);
    assert_eq!(
        report["findings"][0]["related"].as_array().unwrap().len(),
        2
    );
    check("max_go_exported_types: 2", &files, 0);
    check("max_go_exported_types: true", &files, 2);
}

#[test]
fn go_package_roles_distinguish_structs_and_named_scalars() {
    let file = [(
        "ports/api.go",
        "package ports\ntype API interface{ Run() }\n",
    )];
    check("go_package_contents: {only: interfaces}", &file, 0);
    check("go_package_contents: {only: structs}", &file, 1);
    check(
        "go_package_contents: {only: structs}",
        &[("a.go", "package p\ntype A int\n")],
        1,
    );
    check(
        "go_package_contents: {only: structs}",
        &[("a.go", "package p\ntype A struct{}\n")],
        0,
    );
    check(
        "go_package_contents: {only: no_functions}",
        &[("a.go", "package p\nfunc Run() {}\n")],
        1,
    );
    check("go_package_contents: {only: invalid}", &file, 2);
}

#[test]
fn private_results_are_resolved_in_the_declaring_package() {
    let rule = "no_go_private_results: true";
    let data = (
        "data.go",
        "package api\ntype row struct{}\ntype Row struct{}\n",
    );
    let mut files = [
        data,
        (
            "api.go",
            "package api\nfunc Find() (rows []*row, err error) {return}\n",
        ),
    ];
    let hit = check(rule, &files, 1);
    assert_eq!(hit["findings"][0]["file"], "api.go");
    files[1].1="package api\nfunc Find() (rows []*Row, err error) {return}\nfunc find() row {return row{}}\n";
    check(rule, &files, 0);
}

#[test]
fn interfaces_belong_to_the_consumer_or_a_ports_package() {
    let rule = "go_interface_ownership: true";
    let files=[("go.mod","module example.org/app\n"),("data/a.go","package storage\ntype Read interface { Get() }\ntype Db struct{}\n"),("app/run.go","package app\nimport dep \"example.org/app/data\"\nfunc Run(r dep.Read, db dep.Db) {}\n")];
    let report = check(rule, &files, 1);
    assert_eq!(report["findings"].as_array().unwrap().len(), 1);
    assert_eq!(report["findings"][0]["line"], 3);
    check("go_interface_ownership: {ports: [data]}", &files, 0);
    check("go_interface_ownership: {exclude: ['app/**']}", &files, 0);
}

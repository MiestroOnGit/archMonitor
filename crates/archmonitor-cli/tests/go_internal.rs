//! `internal` directories in Go follow the rule of the Go compiler.

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

#[test]
fn go_internal_packages_are_open_below_their_parent() {
    let dir = TempDir::new().unwrap();
    let write = |path: &str, contents: &str| {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    };
    write(
        "archmonitor.yaml",
        "severity: error\nrules:\n  no_internal_imports: true\n",
    );
    write("go.mod", "module m\n");
    write("internal/db/db.go", "package db\n");
    write("cmd/main.go", "package main\n\nimport \"m/internal/db\"\n");
    let check = || {
        cargo_bin_cmd!("archmonitor")
            .current_dir(dir.path())
            .arg("check")
            .assert()
    };
    check().success();

    write("store/internal/raw/raw.go", "package raw\n");
    write(
        "store/store.go",
        "package store\n\nimport \"m/store/internal/raw\"\n",
    );
    check().success();
    write(
        "cmd/bad.go",
        "package main\n\nimport \"m/store/internal/raw\"\n",
    );
    check().code(1).stdout(contains("1 error(s)"));
}

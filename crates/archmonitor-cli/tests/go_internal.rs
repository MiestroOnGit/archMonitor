//! `internal` directories in Go follow the rule of the Go compiler.

use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use std::fs;
use tempfile::TempDir;

fn check(files: &[(&str, &str)]) -> assert_cmd::assert::Assert {
    let dir = TempDir::new().unwrap();
    let config = "severity: error\nrules:\n  no_internal_imports: true\n";
    for (path, contents) in files.iter().chain(&[("archmonitor.yaml", config)]) {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .arg("check")
        .assert()
}

#[test]
fn an_external_test_may_import_the_package_it_tests() {
    check(&[
        ("go.mod", "module m\n"),
        ("impl/pg/pg.go", "package pg\n"),
        (
            "impl/pg/pg_test.go",
            "package pg_test\n\nimport \"m/impl/pg\"\n",
        ),
    ])
    .success();
}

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

#[test]
fn several_modules_are_compared_by_import_path() {
    let files = [
        ("core/go.mod", "module example.com/mono\n"),
        ("core/internal/x/x.go", "package x\n"),
        ("tools/go.mod", "module example.com/mono/tools\n"),
        (
            "tools/main.go",
            "package main\n\nimport \"example.com/mono/internal/x\"\n",
        ),
    ];
    check(&files).success();

    let mut other = files;
    other[2] = ("tools/go.mod", "module example.com/other\n");
    check(&other).code(1);
}

#[test]
fn an_internal_directory_at_the_root_of_a_module_is_open_to_the_module() {
    check(&[
        ("go.mod", "module m\n"),
        ("main.go", "package main\n\nimport \"m/internal/x\"\n"),
        ("internal/x/x.go", "package x\n"),
        ("internal/y/y.go", "package y\n\nimport \"m/internal/x\"\n"),
    ])
    .success();
}

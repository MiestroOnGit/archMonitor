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
fn only_other_modules_have_to_use_the_facade() {
    let rule="no_internal_imports: true\nencapsulation:\n  modules: [{root: src/orders, files: [src/orders/api.ts]}]";
    let mut files = [
        ("src/app/a.ts", "import '../orders/db/query';"),
        ("src/orders/api.ts", "import './db/query';"),
        ("src/orders/db/query.ts", "export {};"),
    ];
    let hit = check(rule, &files, 1);
    assert_eq!(hit["findings"].as_array().unwrap().len(), 1);
    files[0].1 = "import '../orders/api';";
    check(rule, &files, 0);
}

#[test]
fn api_packages_are_exact() {
    let rule="no_internal_imports: true\nencapsulation:\n  modules: [{root: shop.orders, packages: [shop.orders]}]";
    let files = [
        (
            "src/App.java",
            "package shop.app;\nimport shop.orders.jdbc.Db;\nclass App {}",
        ),
        (
            "src/Db.java",
            "package shop.orders.jdbc; public class Db {}",
        ),
    ];
    check(rule, &files, 1);
    check(
        &rule.replace("[shop.orders]", "[shop.orders.jdbc]"),
        &files,
        0,
    );
    check("no_internal_imports: true", &files, 0);
}

#[test]
fn api_roots_support_go_import_paths_and_rust_crate_facades() {
    let go = [
        ("go.mod", "module example.org/demo\n"),
        (
            "app/main.go",
            "package main\nimport _ \"example.org/demo/store/db\"\n",
        ),
        ("store/db/db.go", "package db\n"),
    ];
    let rule="no_internal_imports: true\nencapsulation:\n  modules: [{root: example.org/demo/store, packages: [example.org/demo/store]}]";
    check(rule, &go, 1);
    check(&rule.replace("store]", "store/db]"), &go, 0);
    let mut rust = [
        ("Cargo.toml", "[workspace]\nmembers=['store','app']\n"),
        (
            "store/Cargo.toml",
            "[package]\nname='store'\nversion='1.0.0'\n",
        ),
        (
            "app/Cargo.toml",
            "[package]\nname='app'\nversion='1.0.0'\n[dependencies]\nstore={path='../store'}\n",
        ),
        ("store/src/lib.rs", "pub mod db; pub use db::save;"),
        ("store/src/db.rs", "pub fn save() {}"),
        ("app/src/main.rs", "fn main(){store::db::save();}"),
    ];
    let rule =
        "no_internal_imports: true\nencapsulation:\n  modules: [{root: store, packages: [store]}]";
    check(rule, &rust, 1);
    rust[5].1 = "fn main(){store::save();}";
    check(rule, &rust, 0);
}

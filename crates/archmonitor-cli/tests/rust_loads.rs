use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

#[test]
fn a_literal_include_preserves_the_importing_module_for_bans() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("archmonitor.yaml"),
        "severity: error\nrules:\n  forbidden_dependencies: {forbidden: [{from: demo::domain, to: demo::store}]}").unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"",
    )
    .unwrap();
    fs::write(root.join("src/lib.rs"), "mod domain; mod store;").unwrap();
    fs::write(root.join("src/domain.rs"), "include!(\"impl.rs\");").unwrap();
    fs::write(root.join("src/store.rs"), "pub struct Row;").unwrap();
    fs::write(root.join("src/impl.rs"), "use crate::store::Row;").unwrap();
    let check = || {
        cargo_bin_cmd!("archmonitor")
            .current_dir(root)
            .args(["check", "--format", "json"])
            .assert()
    };
    let result = check().code(1);
    let report: Value = serde_json::from_slice(&result.get_output().stdout).unwrap();
    assert_eq!(report["findings"][0]["rule_id"], "forbidden_dependencies");
    assert_eq!(report["findings"][0]["line"], 1);
    fs::write(root.join("src/impl.rs"), "pub struct Row;").unwrap();
    check().code(0);
}

#[test]
fn duplicate_loads_are_confined_to_one_crate_and_point_to_both_sites() {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("archmonitor.yaml"),
        "severity: error\nrules: {no_duplicate_rust_loads: true}",
    )
    .unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"",
    )
    .unwrap();
    fs::write(root.join("src/common.rs"), "pub struct Part;").unwrap();
    fs::write(root.join("src/main.rs"), "mod common; fn main() {}").unwrap();
    let check = |source: &str, status: i32| -> Value {
        fs::write(root.join("src/lib.rs"), source).unwrap();
        let result = cargo_bin_cmd!("archmonitor")
            .current_dir(root)
            .args(["check", "--format", "json"])
            .assert()
            .code(status);
        serde_json::from_slice(&result.get_output().stdout).unwrap()
    };
    for (source, line) in [
        ("mod common;\n#[path=\"common.rs\"]\nmod copy;", 3),
        ("include!(\"common.rs\");\ninclude!(\"common.rs\");", 2),
    ] {
        let report = check(source, 1);
        let findings = report["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0]["rule_id"], "no_duplicate_rust_loads");
        assert_eq!(findings[0]["file"], "src/lib.rs");
        assert_eq!(findings[0]["line"], line);
        assert_eq!(findings[0]["related"][0]["line"], 1);
    }
    check(
        "mod common;\n#[cfg(test)]\n#[path=\"common.rs\"] mod copy;",
        0,
    );
    check(
        "mod common;\nmacro_rules! maybe { ($x:ident) => { mod common; } }",
        0,
    );
}

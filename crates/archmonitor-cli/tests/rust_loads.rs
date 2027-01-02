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

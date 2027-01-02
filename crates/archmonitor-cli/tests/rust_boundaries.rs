//! Rust policies distinguish visibility and dependency paths within one crate.
use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::Value;
use std::fs;
use tempfile::TempDir;

fn write(dir: &TempDir, path: &str, text: &str) {
    let path = dir.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}
fn project() -> TempDir {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "Cargo.toml",
        "[package]\nname='demo'\nversion='0.1.0'\n",
    );
    write(&dir, "src/lib.rs", "mod store;\nmod client;\n");
    dir
}

fn check(dir: &TempDir, code: i32) -> Value {
    let checked = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["check", "--format", "json", "--fail-on", "warn"])
        .assert()
        .code(code);
    serde_json::from_slice(&checked.get_output().stdout).unwrap()
}

#[test]
fn crate_items_are_private_to_their_declaring_module_only_on_request() {
    let dir = project();
    let definition = "pub(crate) struct Key;\npub(crate) fn open() {}\npub struct Public;\n";
    write(&dir, "src/store.rs", definition);
    write(&dir,"src/client.rs","use crate::store::{Key as Id, Public};\nuse crate::store as data;\nfn read(_:Id) {data::open();}\n");
    write(
        &dir,
        "archmonitor.yaml",
        "severity: error\nrules: {no_internal_imports: true}\n",
    );
    check(&dir, 0);
    write(
        &dir,
        "archmonitor.yaml",
        "severity: error\nrules: {no_internal_imports: {rust_crate_items: true}}\n",
    );
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 2, "{report}");
    for (line, declared) in [(1, 1), (3, 2)] {
        let item = found.iter().find(|f| f["line"] == line).unwrap();
        assert_eq!(item["rule_id"], "no_internal_imports");
        assert_eq!(item["file"], "src/client.rs");
        assert_eq!(item["related"][0]["file"], "src/store.rs");
        assert_eq!(item["related"][0]["line"], declared);
    }
    write(
        &dir,
        "src/store.rs",
        &definition.replace("pub(crate)", "pub"),
    );
    check(&dir, 0);
}

#[test]
fn a_restricted_module_can_use_its_own_items() {
    let dir = project();
    write(
        &dir,
        "archmonitor.toml",
        "severity='error'\n[rules.no_internal_imports]\nrust_crate_items=true\n",
    );
    write(
        &dir,
        "src/store.rs",
        "pub(crate) mod cache {pub fn reset(){} fn call(){crate::store::cache::reset();}}",
    );
    write(
        &dir,
        "src/client.rs",
        "fn clean(){crate::store::cache::reset();}",
    );
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{report}");
    write(&dir,"src/client.rs","// archmonitor:ignore no_internal_imports -- bridge for migration\nfn clean(){crate::store::cache::reset();}");
    check(&dir, 0);
}

#[test]
fn external_bans_still_apply_to_one_rust_module() {
    let dir = project();
    write(
        &dir,
        "archmonitor.yaml",
        r#"severity: error
rules:
  forbidden_dependencies:
    forbidden: [{from: 'demo::client', external: 'std::fs'}]
"#,
    );
    write(&dir, "src/store.rs", "use std::fs::File;\n");
    write(&dir, "src/client.rs", "fn load(){std::fs::read(\"data\");}");
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["file"], "src/client.rs");
    write(&dir, "src/client.rs", "fn load(){}");
    check(&dir, 0);
}

#[test]
fn duplicate_targets_are_uncertain() {
    let dir = project();
    write(
        &dir,
        "archmonitor.yaml",
        "rules: {no_internal_imports: {rust_crate_items: true}}\n",
    );
    write(
        &dir,
        "src/store.rs",
        "pub(crate) struct Key;\npub(crate) struct Key;\n",
    );
    write(&dir, "src/client.rs", "use crate::store::Key;");
    let report = check(&dir, 0);
    assert!(report["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap().contains("ambiguous pub(crate)")));
}

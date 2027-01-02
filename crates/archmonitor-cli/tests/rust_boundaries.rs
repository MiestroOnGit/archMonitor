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

fn workspace() -> TempDir {
    let dir = TempDir::new().unwrap();
    write(&dir, "Cargo.toml", "[workspace]\nmembers=['api','store']\n");
    write(
        &dir,
        "api/Cargo.toml",
        "[package]\nname='api'\nversion='0.1.0'\n[dependencies]\nstore={path='../store'}\n",
    );
    write(
        &dir,
        "store/Cargo.toml",
        "[package]\nname='store'\nversion='0.1.0'\n",
    );
    write(
        &dir,
        "store/src/lib.rs",
        "pub mod internal;\npub use internal::Row as Record;\npub struct Public;\n",
    );
    write(&dir, "store/src/internal.rs", "pub struct Row;\n");
    write(
        &dir,
        "archmonitor.toml",
        "severity='error'\n[rules.no_internal_imports]\nrust_public_signatures=true\n",
    );
    dir
}

#[test]
fn public_signatures_follow_renamed_imports_and_type_aliases() {
    let dir = workspace();
    let source = r#"use store::Record as Raw;
type ResultRow = Raw;
pub fn load() -> Option<ResultRow> { None }
fn private(_: Raw) {}
pub fn body_only(){ let _:Option<Raw>=None; }
pub struct View {pub row: Raw, hidden: Raw}
pub trait Repo {fn save(&self, value: Raw);}
impl View {pub fn first(&self) -> &Raw {&self.row}}
mod hidden {use store::Record; pub fn private(_:Record){}}
pub fn generic<Raw>(_: Raw){}
"#;
    write(&dir, "api/src/lib.rs", source);
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 4, "{report}");
    for line in [3, 6, 7, 8] {
        let found = found.iter().find(|f| f["line"] == line).unwrap();
        assert_eq!(found["file"], "api/src/lib.rs");
        assert_eq!(found["rule_id"], "no_internal_imports");
        assert_eq!(found["related"][0]["file"], "store/src/internal.rs");
    }
    write(
        &dir,
        "archmonitor.toml",
        "severity='error'\n[rules]\nno_internal_imports=true\n",
    );
    check(&dir, 0);
    write(
        &dir,
        "archmonitor.toml",
        "severity='error'\n[rules.no_internal_imports]\nrust_public_signatures=true\n",
    );
    write(
        &dir,
        "api/src/lib.rs",
        &source.replace("store::Record", "store::Public"),
    );
    check(&dir, 0);
}

#[test]
fn ambiguous_signature_targets_produce_coverage_notes() {
    let dir = workspace();
    write(
        &dir,
        "api/src/lib.rs",
        "use store::Record as Shared;\nuse store::Public as Shared;\npub fn save(_: Shared){}\n",
    );
    let report = check(&dir, 0);
    assert!(
        report["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("ambiguous public type Shared")),
        "{report}"
    );
}

#[test]
fn a_qualified_public_type_reports_the_signature_once() {
    let dir = workspace();
    write(
        &dir,
        "api/src/lib.rs",
        "pub fn save(_:store::internal::Row){}\n",
    );
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["related"][0]["file"], "store/src/internal.rs");
}

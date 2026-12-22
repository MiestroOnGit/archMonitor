#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use archmonitor_plugin_api::LanguageFacts;
use extract::extract_root;
use project::{write_crate, TempProject};

fn facts_for(files: &[(&str, &str)]) -> LanguageFacts {
    let project = TempProject::new();
    write_crate(&project.root, "demo", files);
    extract_root(&project.root)
}

/// Edges other than the module tree, as `(line, from, to)`.
fn use_edges(facts: &LanguageFacts) -> Vec<(u32, &str, &str)> {
    facts
        .edges
        .iter()
        .filter(|edge| !edge.raw_target.starts_with("mod "))
        .map(|edge| {
            (
                edge.line,
                edge.from_package.as_str(),
                edge.to_package.as_str(),
            )
        })
        .collect()
}

fn externals(facts: &LanguageFacts) -> Vec<&str> {
    facts
        .unresolved
        .iter()
        .map(|item| item.target.as_str())
        .collect()
}

#[test]
fn paths_without_a_use_become_edges() {
    let facts = facts_for(&[
        ("src/lib.rs", "mod domain;\nmod store;\n"),
        ("src/store.rs", "pub fn open() {}\npub struct Row;\n"),
        (
            "src/domain.rs",
            r#"struct Order { row: crate::store::Row }
fn save() { crate::store::open(); }
fn load() -> Vec<super::store::Row> { vec![crate::store::Row] }
mod inner { fn f() { super::super::store::open(); } }
"#,
        ),
    ]);
    let store = "rust:demo::store";
    assert_eq!(
        use_edges(&facts),
        [
            (1, "rust:demo::domain", store),
            (2, "rust:demo::domain", store),
            (3, "rust:demo::domain", store),
            (4, "rust:demo::domain::inner", store),
        ]
    );
}

#[test]
fn imported_names_do_not_repeat_the_use_edge() {
    let facts = facts_for(&[
        ("src/lib.rs", "mod domain;\nmod store;\n"),
        ("src/store.rs", "pub fn open() {}\n"),
        (
            "src/domain.rs",
            "fn save() { store::open(); }\nuse crate::store;\n",
        ),
    ]);
    assert_eq!(
        use_edges(&facts),
        [(2, "rust:demo::domain", "rust:demo::store")]
    );
}

#[test]
fn only_crate_like_names_count_as_external() {
    let facts = facts_for(&[(
        "src/lib.rs",
        r#"#[allow(clippy::all)]
#[derive(serde::Serialize)]
struct A;
enum mode_t { Read }
fn f() { Vec::<u8>::new(); u32::MAX; reqwest::get(); Self::x(); mode_t::Read; }
"#,
    )]);
    assert_eq!(externals(&facts), ["serde::Serialize", "reqwest::get"]);
}

#[test]
fn integration_tests_share_a_common_module() {
    let facts = facts_for(&[
        ("src/lib.rs", ""),
        ("tests/api.rs", "mod common;\nuse common::setup;\n"),
        ("tests/common/mod.rs", "pub fn setup() {}\n"),
    ]);
    assert!(externals(&facts).is_empty(), "{:?}", facts.unresolved);
    let common = facts
        .edges
        .iter()
        .find(|edge| edge.raw_target == "mod common")
        .expect("mod common resolves");
    assert_eq!(
        common.to_file.as_deref(),
        Some(std::path::Path::new("tests/common/mod.rs"))
    );
}

#[test]
fn a_shared_test_module_may_have_modules_of_its_own() {
    let facts = facts_for(&[
        ("src/lib.rs", ""),
        ("tests/api.rs", "mod common;\n"),
        ("tests/common.rs", "pub mod helpers;\n"),
        ("tests/common/helpers.rs", "pub fn help() {}\n"),
    ]);
    let helpers = facts
        .edges
        .iter()
        .find(|edge| edge.raw_target == "mod helpers")
        .expect("mod helpers resolves");
    assert_eq!(
        helpers.to_file.as_deref(),
        Some(std::path::Path::new("tests/common/helpers.rs"))
    );
    assert!(externals(&facts).is_empty(), "{:?}", facts.unresolved);
}

#[test]
fn macro_variables_in_paths_are_understood() {
    let facts = facts_for(&[
        ("src/lib.rs", "mod app;\nmod store;\n"),
        ("src/store.rs", "pub fn open() {}\n"),
        (
            "src/app.rs",
            r#"macro_rules! m {
    ($x:ident) => {
        $crate::store::open();
        $x::store::open();
        <$x as Default>::store::open();
        ::serde::to_string()
    };
}
"#,
        ),
    ]);
    assert_eq!(
        use_edges(&facts),
        [(3, "rust:demo::app", "rust:demo::store")]
    );
    assert_eq!(externals(&facts), ["serde::to_string"]);
}

#[test]
fn paths_below_an_imported_module_reach_its_submodules() {
    let facts = facts_for(&[
        ("src/lib.rs", "mod app;\nmod store;\n"),
        ("src/store/mod.rs", "pub mod db;\npub struct Row;\n"),
        ("src/store/db.rs", "pub fn query() {}\n"),
        (
            "src/app.rs",
            "use crate::store;\nuse crate::store as s;\nfn f() {\n  store::db::query();\n  s::db::query();\n  store::Row;\n}\n",
        ),
    ]);
    let (app, store, db) = ("rust:demo::app", "rust:demo::store", "rust:demo::store::db");
    assert_eq!(
        use_edges(&facts),
        [(1, app, store), (2, app, store), (4, app, db), (5, app, db)]
    );
}

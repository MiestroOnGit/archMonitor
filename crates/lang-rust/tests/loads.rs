#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use extract::extract_root;
use project::{write_crate, TempProject};
use std::path::Path;

#[test]
fn includes_share_the_loading_module_and_respect_test_gates() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "demo",
        &[
            ("src/lib.rs", "mod api;\nmod store;"),
            (
                "src/api.rs",
                r##"include!("parts/body.rs"); include!(r#"parts/extra.rs"#);
#[cfg(test)]
include!("tests/helper.rs");
include!(concat!(env!("OUT_DIR"), "/generated.rs"));
"##,
            ),
            ("src/parts/body.rs", "include!(\"../helper.rs\");"),
            ("src/parts/extra.rs", "pub struct Extra;"),
            ("src/helper.rs", "use crate::store::Record;"),
            ("src/store.rs", "pub struct Record;"),
            ("src/tests/helper.rs", "pub struct Fixtures;"),
        ],
    );
    let facts = extract_root(&project.root);
    let loads: Vec<_> = facts
        .edges
        .iter()
        .filter(|edge| edge.raw_target.starts_with("include!"))
        .collect();
    assert_eq!(loads.len(), 4, "{loads:?}");
    assert!(loads
        .iter()
        .all(|edge| edge.to_package.as_str() == "rust:demo::api"));
    assert!(loads.iter().any(|edge| edge.line == 3 && edge.in_test));
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target.contains("unresolved expansion")));
    assert!(facts
        .edges
        .iter()
        .any(|edge| edge.from_file == Path::new("src/helper.rs")
            && edge.from_package.as_str() == "rust:demo::api"
            && edge.to_package.as_str() == "rust:demo::store"));
}

#[test]
fn a_single_literal_arm_loads_files_at_its_invocation() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "demo",
        &[
            (
                "src/lib.rs",
                r#"macro_rules! load { () => { mod data; include!("body.rs"); } }
macro_rules! possible { ($kind:ident) => { mod hidden; } }
load!();
possible!(unknown);
"#,
            ),
            ("src/body.rs", "pub struct Included;"),
            ("src/data.rs", "pub struct Data;"),
            ("src/hidden.rs", "pub struct Hidden;"),
        ],
    );
    let facts = extract_root(&project.root);
    for file in ["src/data.rs", "src/body.rs"] {
        assert!(
            facts
                .edges
                .iter()
                .any(|edge| edge.line == 3 && edge.to_file.as_deref() == Some(Path::new(file))),
            "{:?}",
            facts.edges
        );
    }
    assert!(facts
        .unresolved
        .iter()
        .any(|item| item.target.contains("macro expansion: mod hidden")));
    assert!(facts
        .edges
        .iter()
        .all(|edge| edge.to_file.as_deref() != Some(Path::new("src/hidden.rs"))));
}

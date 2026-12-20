#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use extract::extract_root;
use project::{write_crate, TempProject};

#[test]
fn partial_parse_recovers_facts() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub struct Good;
pub trait Contract {}
impl Contract for Good {}
fn broken( {
"#,
        )],
    );

    let facts = extract_root(&project.root);
    assert!(
        facts.types.iter().any(|ty| ty.name == "Good"),
        "recovered types: {:?}",
        facts.types
    );
    assert!(facts.types.iter().any(|ty| ty.name == "Contract"));
    assert!(!facts.implementations.is_empty());
    assert!(!facts.diagnostics.is_empty());
}

#[path = "harness/extract.rs"]
mod extract;

use extract::extract_root;
use std::path::PathBuf;

fn fixture_root(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/rust")
        .join(name)
}

#[test]
fn pass_fixture_extracts_workspace_crates() {
    let root = fixture_root("pass");
    let facts = extract_root(&root);
    assert!(facts.packages.iter().any(|pkg| pkg.name == "greeter"));
    assert!(facts
        .packages
        .iter()
        .any(|pkg| pkg.name == "greeter::english"));
    assert!(facts.packages.iter().any(|pkg| pkg.name == "app"));
    assert!(facts
        .types
        .iter()
        .any(|ty| ty.name == "Greeter" && ty.is_contract));
    assert!(facts.implementations.iter().any(|item| {
        facts
            .types
            .iter()
            .any(|ty| ty.id == item.contract && ty.name == "Greeter")
    }));
    assert!(facts.edges.iter().any(|edge| {
        edge.from_package.as_str() == "rust:app" && edge.to_package.as_str() == "rust:greeter"
    }));
    let english = facts
        .injections
        .iter()
        .find(|item| item.type_id.as_str().contains("English"))
        .expect("English::new");
    assert_eq!(english.collaborator_count, 0, "a String is a plain value");
}

#[test]
fn fail_fixture_extracts_rule_inputs() {
    let root = fixture_root("fail");
    let facts = extract_root(&root);
    let orphan = facts
        .types
        .iter()
        .find(|ty| ty.name == "Orphan")
        .expect("Orphan trait");
    assert!(orphan.is_contract);
    assert!(
        facts
            .implementations
            .iter()
            .all(|item| item.contract != orphan.id),
        "Orphan should have no implementations"
    );
    assert!(facts
        .injections
        .iter()
        .any(|item| item.collaborator_count == 9));
    assert!(facts.edges.iter().any(|edge| {
        edge.from_package.as_str() == "rust:failing::cycle_a"
            && edge.to_package.as_str() == "rust:failing::cycle_b"
    }));
    assert!(facts.edges.iter().any(|edge| {
        edge.from_package.as_str() == "rust:failing::cycle_b"
            && edge.to_package.as_str() == "rust:failing::cycle_a"
    }));
}

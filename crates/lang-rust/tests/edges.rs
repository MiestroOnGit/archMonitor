#[path = "harness/edges.rs"]
mod edges_support;
#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use edges_support::{edge_debug, has_edge, package_names, write_use_mod_project};
use extract::extract_root;
use project::TempProject;

#[test]
fn discovers_use_mod_packages() {
    let project = TempProject::new();
    write_use_mod_project(&project.root);
    let facts = extract_root(&project.root);
    let packages = package_names(&facts);
    assert!(packages.contains(&"demo"), "packages: {packages:?}");
    assert!(
        packages.contains(&"demo::english"),
        "packages: {packages:?}"
    );
    assert!(packages.contains(&"demo::api"), "packages: {packages:?}");
    assert!(
        packages.contains(&"demo::api::handlers"),
        "packages: {packages:?}"
    );
}

#[test]
fn records_mod_and_local_use_edges() {
    let project = TempProject::new();
    write_use_mod_project(&project.root);
    let facts = extract_root(&project.root);
    let edges = edge_debug(&facts);
    assert!(
        has_edge(
            &facts,
            "rust:demo",
            "rust:demo::english",
            Some("mod english")
        ),
        "missing mod english edge: {edges:?}"
    );
    assert!(
        has_edge(
            &facts,
            "rust:demo",
            "rust:demo::english",
            Some("english::English")
        ),
        "missing use english::English edge: {edges:?}"
    );
}

#[test]
fn resolves_crate_super_self_use_edges() {
    let project = TempProject::new();
    write_use_mod_project(&project.root);
    let facts = extract_root(&project.root);
    let edges = edge_debug(&facts);
    assert!(
        has_edge(
            &facts,
            "rust:demo::english",
            "rust:demo",
            Some("crate::Greeter")
        ),
        "missing crate::Greeter edge: {edges:?}"
    );
    assert!(
        has_edge(&facts, "rust:demo::api", "rust:demo::api::handlers", None),
        "missing self:: handlers edge: {edges:?}"
    );
    assert!(
        has_edge(
            &facts,
            "rust:demo::api::handlers",
            "rust:demo::english",
            Some("super::super::english::English")
        ),
        "missing super::super edge: {edges:?}"
    );
}

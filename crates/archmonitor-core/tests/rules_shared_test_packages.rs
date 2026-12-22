//! Production and test code that share a package.

#[path = "common/edges.rs"]
mod edges;
#[path = "common/packages.rs"]
mod packages;
#[path = "common/policy.rs"]
mod policy;

use archmonitor_core::{ArchGraph, RuleValue};
use archmonitor_plugin_api::LanguageId;
use edges::edge;
use packages::{insert_package, package};
use policy::{evaluate, findings_for, policies_from_values};

const STORE: &str = "src/main/java/store/Store.java";
const STORE_IT: &str = "src/it/tests/store/StoreIT.java";
const WEB: &str = "src/main/java/web/Web.java";
const FAKE: &str = "src/test/java/fakes/Fake.java";

/// `store` holds a test that sorts before its production file, so the path of
/// the package is a test directory.
fn graph() -> ArchGraph {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    for (name, path, files) in [
        ("store", "src/it/tests/store", &[STORE_IT, STORE][..]),
        ("web", "src/main/java/web", &[WEB]),
        ("fakes", "src/test/java/fakes", &[FAKE]),
    ] {
        insert_package(&mut graph, package(&java, name, path, None, files));
    }
    graph
}

fn lines(edges: &[(&str, &str, &str, Option<&str>)]) -> Vec<Option<u32>> {
    let java = LanguageId::java();
    let mut graph = graph();
    graph.edges = (1..)
        .zip(edges)
        .map(|(line, (from, from_file, to, to_file))| {
            edge(&java, from, from_file, to, *to_file, line)
        })
        .collect();
    let policies =
        policies_from_values(&[("no_production_depends_on_test", RuleValue::Bool(true))]);
    findings_for(evaluate(&graph, &policies), "no_production_depends_on_test")
        .iter()
        .map(|finding| finding.line)
        .collect()
}

#[test]
fn the_files_decide_and_not_the_package() {
    let found = lines(&[
        ("web", WEB, "store", Some(STORE)),
        ("web", WEB, "store", Some(STORE_IT)),
        ("store", STORE, "fakes", Some(FAKE)),
        ("store", STORE_IT, "fakes", Some(FAKE)),
    ]);
    assert_eq!(found, [Some(2), Some(3)]);
}

#[test]
fn a_package_is_a_test_when_all_of_its_files_are() {
    let found = lines(&[("web", WEB, "store", None), ("web", WEB, "fakes", None)]);
    assert_eq!(found, [Some(2)]);
}

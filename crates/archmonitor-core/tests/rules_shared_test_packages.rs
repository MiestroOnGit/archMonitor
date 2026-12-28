//! Production and test code that share a package.

#[path = "common/edges.rs"]
mod edges;
#[path = "common/packages.rs"]
mod packages;
#[path = "common/policy.rs"]
mod policy;

use archmonitor_core::{ArchGraph, RuleTable, RuleValue};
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

/// Whether `web` and `store` form a cycle when `from_file` closes it.
fn is_cycle(from_file: &str, in_test: bool, test_paths: Option<&str>) -> bool {
    let java = LanguageId::java();
    let mut graph = graph();
    let mut back = edge(&java, "store", from_file, "web", Some(WEB), 2);
    back.in_test = in_test;
    graph.edges = vec![edge(&java, "web", WEB, "store", Some(STORE), 1), back];
    let globs = test_paths.map(|glob| RuleTable {
        enabled: Some(false),
        test_paths: Some(vec![glob.to_string()]),
        ..RuleTable::default()
    });
    let policies = policies_from_values(&[
        ("no_package_cycles", RuleValue::Bool(true)),
        (
            "no_production_depends_on_test",
            globs.map_or(RuleValue::Bool(false), |table| {
                RuleValue::Table(Box::new(table))
            }),
        ),
    ]);
    !findings_for(evaluate(&graph, &policies), "no_package_cycles").is_empty()
}

#[test]
fn an_import_in_a_test_closes_no_cycle() {
    assert!(is_cycle(STORE, false, None));
    assert!(!is_cycle(STORE_IT, false, None));
    assert!(!is_cycle(STORE, true, None));
}

#[test]
fn test_paths_name_the_tests_of_every_rule() {
    let glob = Some("src/main/java/store/**");
    assert!(!is_cycle(STORE, false, glob));
    assert!(is_cycle(STORE_IT, false, glob));
}

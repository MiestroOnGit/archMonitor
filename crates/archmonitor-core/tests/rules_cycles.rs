#[path = "common/edges.rs"]
mod edges;
#[path = "common/packages.rs"]
mod packages;
#[path = "common/policy.rs"]
mod policy;

use archmonitor_core::{ArchGraph, Finding, RuleValue};
use archmonitor_plugin_api::LanguageId;
use edges::edge;
use packages::{insert_package, package};
use policy::{evaluate, findings_for, policies_from_values};

/// Report cycles for edges given as `(from, to, line)` between files `<name>.java`.
fn cycles(dependencies: &[(&str, &str, u32)]) -> Vec<Finding> {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    for (from, to, line) in dependencies {
        let file = format!("{from}.java");
        for name in [from, to] {
            insert_package(&mut graph, package(&java, name, name, None, &[]));
        }
        graph.edges.push(edge(&java, from, &file, to, None, *line));
    }
    let policies = policies_from_values(&[("no_package_cycles", RuleValue::Bool(true))]);
    findings_for(evaluate(&graph, &policies), "no_package_cycles")
}

#[test]
fn cycle_follows_real_dependencies_and_names_each_import() {
    // Alphabetical order would claim a -> b, which does not exist.
    let findings = cycles(&[("a", "c", 1), ("c", "b", 2), ("b", "a", 3)]);
    assert_eq!(findings.len(), 1);
    let finding = &findings[0];
    assert_eq!(finding.message, "package cycle: a -> c -> b -> a");
    assert_eq!(finding.line, Some(1));
    let related: Vec<_> = finding
        .related
        .iter()
        .map(|item| (item.file.to_str().unwrap(), item.line))
        .collect();
    assert_eq!(
        related,
        [
            ("a.java", Some(1)),
            ("c.java", Some(2)),
            ("b.java", Some(3))
        ]
    );
}

#[test]
fn larger_tangle_reports_its_shortest_cycle() {
    let findings = cycles(&[
        ("a", "b", 1),
        ("b", "c", 2),
        ("c", "a", 3),
        ("b", "a", 4),
        ("d", "a", 5),
    ]);
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].message,
        "package cycle: a -> b -> a (shortest of the cycles that tangle 3 packages)"
    );
}

#[test]
fn the_shortest_cycle_may_leave_out_the_first_package() {
    let findings = cycles(&[("a", "b", 1), ("b", "c", 2), ("c", "a", 3), ("c", "b", 4)]);
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].message,
        "package cycle: b -> c -> b (shortest of the cycles that tangle 3 packages)"
    );
    assert_eq!(findings[0].package.as_deref(), Some("b"));
}

use super::support::{edge_is_resolved, finding, package_rule, path_excluded};
use super::test_paths::is_test_path;
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::PolicyIndex;
use crate::report::Finding;
use std::path::Path;

pub struct NoProductionDependsOnTest;

impl Rule for NoProductionDependsOnTest {
    fn id(&self) -> &'static str {
        "no_production_depends_on_test"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for edge in &graph.edges {
            if edge.in_test || !edge_is_resolved(graph, &edge.to_package) {
                continue;
            }
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            let Some(rule) = package_rule(policies, from, self.id()) else {
                continue;
            };
            let is_test = |path: &Path| is_test_path(path, &rule.params.test_paths);
            if is_test(&edge.from_file) {
                continue;
            }
            if path_excluded(&edge.from_file, &rule.params.exclude) {
                continue;
            }
            let target_is_test = match &edge.to_file {
                Some(file) => is_test(file),
                None => graph
                    .packages
                    .get(&edge.to_package)
                    .is_some_and(|package| is_test_package(package, is_test)),
            };
            if !target_is_test {
                continue;
            }
            findings.push(finding(
                self.id(),
                rule.severity,
                format!(
                    "production package {} depends on test target {}",
                    from.name, edge.raw_target
                ),
                Some(edge.from_file.clone()),
                Some(edge.line),
                Some(from.name.clone()),
                None,
            ));
        }
        findings
    }
}

/// A package can hold production and test files side by side, as Java packages
/// do in `src/main` and `src/test`, so one test file does not make it a test.
fn is_test_package(package: &GraphPackage, is_test: impl Fn(&Path) -> bool) -> bool {
    is_test(Path::new(&package.name))
        || (!package.files.is_empty() && package.files.iter().all(|file| is_test(file)))
}

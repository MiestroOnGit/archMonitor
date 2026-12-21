use super::support::{edge_is_resolved, finding, package_rule, path_excluded};
use super::test_paths::is_test_path;
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

pub struct NoProductionDependsOnTest;

impl Rule for NoProductionDependsOnTest {
    fn id(&self) -> &'static str {
        "no_production_depends_on_test"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for edge in &graph.edges {
            if !edge_is_resolved(graph, &edge.to_package) {
                continue;
            }
            if is_test_path(&edge.from_file) {
                continue;
            }
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            if is_test_path(&from.path) {
                continue;
            }
            let Some(rule) = package_rule(policies, from, self.id()) else {
                continue;
            };
            if path_excluded(&edge.from_file, &rule.params.exclude) {
                continue;
            }
            let target_is_test = edge
                .to_file
                .as_ref()
                .map(|file| is_test_path(file))
                .unwrap_or(false)
                || graph
                    .packages
                    .get(&edge.to_package)
                    .map(|package| {
                        is_test_path(&package.path)
                            || is_test_path(std::path::Path::new(&package.name))
                    })
                    .unwrap_or(false);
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

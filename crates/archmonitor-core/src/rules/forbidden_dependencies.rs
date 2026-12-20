use super::support::{edge_is_resolved, finding, package_rule, subject_matches_glob};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

pub struct ForbiddenDependencies;

impl Rule for ForbiddenDependencies {
    fn id(&self) -> &'static str {
        "forbidden_dependencies"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for edge in &graph.edges {
            if !edge_is_resolved(graph, &edge.to_package) {
                continue;
            }
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            let Some(to) = graph.packages.get(&edge.to_package) else {
                continue;
            };
            let Some(rule) = package_rule(policies, from, self.id()) else {
                continue;
            };
            if rule.params.forbidden.is_empty() {
                continue;
            }
            for (from_glob, to_glob) in &rule.params.forbidden {
                if subject_matches_glob(from_glob, from) && subject_matches_glob(to_glob, to) {
                    findings.push(finding(
                        self.id(),
                        rule.severity,
                        format!(
                            "package {} is forbidden from depending on package {} ({} -> {})",
                            from.name, to.name, from_glob, to_glob
                        ),
                        Some(edge.from_file.clone()),
                        Some(edge.line),
                        Some(from.name.clone()),
                        None,
                    ));
                    break;
                }
            }
        }
        findings
    }
}

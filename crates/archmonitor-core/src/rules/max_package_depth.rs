use super::support::{package_depth, package_finding, package_rule, resolved_max};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

pub struct MaxPackageDepth;

impl Rule for MaxPackageDepth {
    fn id(&self) -> &'static str {
        "max_package_depth"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for package in graph.packages.values() {
            let Some(rule) = package_rule(policies, package, self.id()) else {
                continue;
            };
            let max = resolved_max(&rule.params, 8);
            let depth = package_depth(graph, package);
            if depth > max {
                findings.push(
                    package_finding(
                        &rule,
                        package,
                        format!(
                            "package {} has nesting depth {depth}; maximum is {max}",
                            package.name
                        ),
                    )
                    .measured(depth, max),
                );
            }
        }
        findings
    }
}

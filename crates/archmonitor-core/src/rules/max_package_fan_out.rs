use super::support::{edge_is_resolved, package_finding, package_rule, resolved_max};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeMap, BTreeSet};

pub struct MaxPackageFanOut;

impl Rule for MaxPackageFanOut {
    fn id(&self) -> &'static str {
        "max_package_fan_out"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut fan_out: BTreeMap<PackageId, BTreeSet<PackageId>> = BTreeMap::new();
        for edge in &graph.edges {
            if edge.from_package == edge.to_package {
                continue;
            }
            if !edge_is_resolved(graph, &edge.to_package) {
                continue;
            }
            fan_out
                .entry(edge.from_package.clone())
                .or_default()
                .insert(edge.to_package.clone());
        }

        let mut findings = Vec::new();
        for package in graph.packages.values() {
            let Some(rule) = package_rule(policies, package, self.id()) else {
                continue;
            };
            let max = resolved_max(&rule.params, 12);
            let count = fan_out
                .get(&package.id)
                .map(|targets| targets.len() as u64)
                .unwrap_or(0);
            if count > max {
                findings.push(package_finding(
                    &rule,
                    package,
                    format!(
                        "package {} depends on {count} other package(s); maximum fan-out is {max}",
                        package.name
                    ),
                ));
            }
        }
        findings
    }
}

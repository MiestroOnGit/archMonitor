use super::support::{edge_is_resolved, package_finding, resolved_max, shared_package_rule};
use super::test_paths::InTestCode;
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
            let from = graph.shared_id(&edge.from_package);
            let to = graph.shared_id(&edge.to_package);
            let counts = from != to && edge_is_resolved(graph, &to);
            if counts && !edge.is_in_test_code(graph, policies) {
                fan_out.entry(from).or_default().insert(to);
            }
        }

        let mut findings = Vec::new();
        for (id, targets) in &fan_out {
            let Some((package, rule)) = shared_package_rule(graph, policies, id, self.id()) else {
                continue;
            };
            let max = resolved_max(&rule.params, 12);
            let count = targets.len() as u64;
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

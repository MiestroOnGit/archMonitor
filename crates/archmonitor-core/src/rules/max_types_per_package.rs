use super::support::{package_finding, package_rule, resolved_max};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use archmonitor_plugin_api::PackageId;
use std::collections::BTreeMap;

pub struct MaxTypesPerPackage;

impl Rule for MaxTypesPerPackage {
    fn id(&self) -> &'static str {
        "max_types_per_package"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut counts: BTreeMap<PackageId, u64> = BTreeMap::new();
        for ty in graph.types.values() {
            *counts.entry(ty.package_id.clone()).or_default() += 1;
        }

        let mut findings = Vec::new();
        for package in graph.packages.values() {
            let Some(rule) = package_rule(policies, package, self.id()) else {
                continue;
            };
            let max = resolved_max(&rule.params, 12);
            let count = counts.get(&package.id).copied().unwrap_or(0);
            if count > max {
                findings.push(
                    package_finding(
                        &rule,
                        package,
                        format!(
                            "package {} contains {count} type(s); maximum is {max}",
                            package.name
                        ),
                    )
                    .measured(count, max),
                );
            }
        }
        findings
    }
}

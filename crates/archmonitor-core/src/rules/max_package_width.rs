use super::support::{package_finding, package_rule, package_width, resolved_max};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

pub struct MaxPackageWidth;

impl Rule for MaxPackageWidth {
    fn id(&self) -> &'static str {
        "max_package_width"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for package in graph.packages.values() {
            let Some(rule) = package_rule(policies, package, self.id()) else {
                continue;
            };
            let max = resolved_max(&rule.params, 20);
            let width = package_width(package);
            if width > max {
                findings.push(package_finding(
                    &rule,
                    package,
                    format!(
                        "package {} has width {width} (subpackages + source modules); maximum is {max}",
                        package.name
                    ),
                ));
            }
        }
        findings
    }
}

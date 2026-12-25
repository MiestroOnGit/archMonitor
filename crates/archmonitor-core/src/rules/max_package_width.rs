use super::support::{package_finding, package_rule, resolved_max};
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::PolicyIndex;
use crate::report::Finding;
use std::collections::HashMap;
use std::path::Path;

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
                ).measured(width, max));
            }
        }
        findings
    }
}

/// Child packages plus source files. A Java package or a C# namespace can lie in
/// several directories, such as `src/main` and `src/test`. The fullest one counts.
fn package_width(package: &GraphPackage) -> u64 {
    let mut directories: HashMap<Option<&Path>, usize> = HashMap::new();
    for file in &package.files {
        *directories.entry(file.parent()).or_default() += 1;
    }
    let widest = directories.into_values().max().unwrap_or(0);
    (package.children.len() + widest) as u64
}

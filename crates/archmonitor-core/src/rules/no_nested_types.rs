use super::support::{finding, type_rule};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

pub struct NoNestedTypes;

impl Rule for NoNestedTypes {
    fn id(&self) -> &'static str {
        "no_nested_types"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for ty in graph.types.values() {
            let nested = ty.is_nested || ty.parent_type.is_some() || ty.nested_in_function;
            if !nested {
                continue;
            }
            let Some(rule) = type_rule(policies, ty, self.id()) else {
                continue;
            };
            if rule.params.allow_static_nested && ty.is_static_nested && !ty.nested_in_function {
                continue;
            }
            findings.push(finding(
                self.id(),
                rule.severity,
                format!(
                    "type {} is nested inside another type or function",
                    ty.qualified_name
                ),
                Some(ty.file.clone()),
                Some(ty.line),
                graph
                    .packages
                    .get(&ty.package_id)
                    .map(|package| package.name.clone()),
                Some(ty.qualified_name.clone()),
            ));
        }
        findings
    }
}

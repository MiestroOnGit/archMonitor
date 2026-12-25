use super::support::{finding, resolved_min, skip_contract_language, type_rule, Implementors};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

pub struct MinInterfaceImplementations;

impl Rule for MinInterfaceImplementations {
    fn id(&self) -> &'static str {
        "min_interface_implementations"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        let implementors = Implementors::new(graph);
        for ty in graph.types.values() {
            if !ty.is_contract || skip_contract_language(&ty.language) {
                continue;
            }
            let Some(rule) = type_rule(policies, ty, self.id()) else {
                continue;
            };
            let min = resolved_min(&rule.params, 1);
            let count = implementors.concrete_count(graph, &ty.id);
            if count < min {
                findings.push(
                    finding(
                        self.id(),
                        rule.severity,
                        format!(
                            "contract {} has {count} concrete implementation(s); minimum is {min}",
                            ty.qualified_name
                        ),
                        Some(ty.file.clone()),
                        Some(ty.line),
                        graph
                            .packages
                            .get(&ty.package_id)
                            .map(|package| package.name.clone()),
                        Some(ty.qualified_name.clone()),
                    )
                    .measured(count, min),
                );
            }
        }
        findings
    }
}

use super::cycle_evidence::Evidence;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::{support::import_rule, test_code::is_test_file_at, Rule};

pub struct NoTypeCycles;

impl Rule for NoTypeCycles {
    fn id(&self) -> &'static str {
        "no_type_cycles"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut evidence = Evidence::new(self.id(), "type", "uses");
        for edge in &graph.type_uses {
            let Some(owner) = graph.types.get(&edge.owner) else {
                continue;
            };
            let target = &graph.types[&edge.target];
            if !graph.is_same_package(&owner.package_id, &target.package_id) {
                continue;
            }
            let Some(from) = graph.packages.get(&owner.package_id) else {
                continue;
            };
            let Some(rule) = import_rule(policies, from, &edge.file, self.id()) else {
                continue;
            };
            if (edge.type_only && rule.params.skip_type_imports)
                || is_test_file_at(policies, &owner.language, &edge.file)
                || is_test_file_at(policies, &target.language, &target.file)
            {
                continue;
            }
            evidence.add(
                &edge.owner,
                &edge.target,
                &edge.file,
                edge.line,
                rule.severity,
                edge.accepted,
            );
        }
        evidence.findings(|id| graph.types[id].qualified_name.clone())
    }
}

use super::support::{edge_is_resolved, finding, package_rule, subject_matches_glob};
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;

pub struct ForbiddenDependencies;

impl Rule for ForbiddenDependencies {
    fn id(&self) -> &'static str {
        "forbidden_dependencies"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for edge in &graph.edges {
            if let Some(finding) = forbidden_edge_finding(self.id(), graph, policies, edge) {
                findings.push(finding);
            }
        }
        findings
    }
}

fn forbidden_edge_finding(
    rule_id: &str,
    graph: &ArchGraph,
    policies: &PolicyIndex,
    edge: &crate::graph::ResolvedEdge,
) -> Option<Finding> {
    if !edge_is_resolved(graph, &edge.to_package) {
        return None;
    }
    let from = graph.packages.get(&edge.from_package)?;
    let to = graph.packages.get(&edge.to_package)?;
    let rule = package_rule(policies, from, rule_id)?;
    if rule.params.forbidden.is_empty() {
        return None;
    }
    matching_forbidden_finding(rule_id, &rule, from, to, edge)
}

fn matching_forbidden_finding(
    rule_id: &str,
    rule: &ResolvedRule,
    from: &GraphPackage,
    to: &GraphPackage,
    edge: &crate::graph::ResolvedEdge,
) -> Option<Finding> {
    for (from_glob, to_glob) in &rule.params.forbidden {
        if subject_matches_glob(from_glob, from) && subject_matches_glob(to_glob, to) {
            return Some(finding(
                rule_id,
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
        }
    }
    None
}

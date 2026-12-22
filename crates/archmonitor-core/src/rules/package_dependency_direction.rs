use super::support::{
    edge_is_resolved, finding, matching_layer, name_or_path_matches_layer, package_rule,
};
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, RuleParams};
use crate::report::Finding;

pub struct PackageDependencyDirection;

impl Rule for PackageDependencyDirection {
    fn id(&self) -> &'static str {
        "package_dependency_direction"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for edge in &graph.edges {
            if graph.is_same_package(&edge.from_package, &edge.to_package) {
                continue;
            }
            if !edge_is_resolved(graph, &edge.to_package) {
                continue;
            }
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            let Some(to) = graph.packages.get(&edge.to_package) else {
                continue;
            };
            let Some(rule) = package_rule(policies, from, self.id()) else {
                continue;
            };
            if rule.params.layers.is_empty() && rule.params.may_depend_on.is_empty() {
                continue;
            }
            if dependency_allowed(from, to, &rule.params) {
                continue;
            }
            findings.push(finding(
                self.id(),
                rule.severity,
                format!(
                    "package {} may not depend on package {}",
                    from.name, to.name
                ),
                Some(edge.from_file.clone()),
                Some(edge.line),
                Some(from.name.clone()),
                None,
            ));
        }
        findings
    }
}

fn dependency_allowed(from: &GraphPackage, to: &GraphPackage, params: &RuleParams) -> bool {
    if let Some(allowed) = matching_may_depend_on(from, params) {
        return allowed
            .iter()
            .any(|target| name_or_path_matches_layer(to, target));
    }

    let Some(from_layer) = matching_layer(from, &params.layers) else {
        return true;
    };
    let Some(to_layer) = matching_layer(to, &params.layers) else {
        return true;
    };
    let from_index = params
        .layers
        .iter()
        .position(|layer| layer == from_layer)
        .unwrap_or(0);
    let to_index = params
        .layers
        .iter()
        .position(|layer| layer == to_layer)
        .unwrap_or(0);
    // Layers are ordered highest to lowest. A layer may depend on itself or a later layer.
    to_index >= from_index
}

fn matching_may_depend_on<'a>(
    package: &GraphPackage,
    params: &'a RuleParams,
) -> Option<&'a Vec<String>> {
    params
        .may_depend_on
        .iter()
        .filter(|(key, _)| name_or_path_matches_layer(package, key))
        .max_by_key(|(key, _)| key.len())
        .map(|(_, allowed)| allowed)
}

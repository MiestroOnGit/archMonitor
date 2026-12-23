use super::support::{
    edge_is_resolved, finding, import_rule, matching_layer, name_or_path_matches_layer,
};
use super::test_paths::InTestCode;
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, RuleParams};
use crate::report::Finding;
use crate::scope::PackageNames;
use std::collections::BTreeMap;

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
            if edge.is_rust_mod_declaration(from) {
                continue;
            }
            let Some(rule) = import_rule(policies, from, &edge.from_file, self.id()) else {
                continue;
            };
            if rule.params.layers.value.is_empty() && rule.params.may_depend_on.value.is_empty() {
                continue;
            }
            let skipped = rule.params.skip_tests && edge.is_in_test_code(graph, policies);
            if skipped || dependency_allowed(from, to, &rule.params) {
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
    let names = |package| PackageNames::new(&params.may_depend_on.directory, package);
    let may_depend_on = &params.may_depend_on.value;
    if let Some((layer, allowed)) = matching_may_depend_on(&names(from), may_depend_on) {
        let to = names(to);
        // As with `layers`, the packages of one entry may use each other.
        let is_same_layer =
            matching_may_depend_on(&to, may_depend_on).is_some_and(|(other, _)| other == layer);
        return is_same_layer
            || allowed
                .iter()
                .any(|target| name_or_path_matches_layer(&to, target));
    }

    let layers = &params.layers.value;
    let names = |package| PackageNames::new(&params.layers.directory, package);
    let Some(from_layer) = matching_layer(&names(from), layers) else {
        return true;
    };
    let Some(to_layer) = matching_layer(&names(to), layers) else {
        return true;
    };
    let from_index = layers
        .iter()
        .position(|layer| layer == from_layer)
        .unwrap_or(0);
    let to_index = layers
        .iter()
        .position(|layer| layer == to_layer)
        .unwrap_or(0);
    // Layers are ordered highest to lowest. A layer may depend on itself or a later layer.
    to_index >= from_index
}

fn matching_may_depend_on<'a>(
    package: &PackageNames<'_>,
    may_depend_on: &'a BTreeMap<String, Vec<String>>,
) -> Option<(&'a String, &'a Vec<String>)> {
    may_depend_on
        .iter()
        .filter(|(key, _)| name_or_path_matches_layer(package, key))
        .max_by_key(|(key, _)| key.len())
}

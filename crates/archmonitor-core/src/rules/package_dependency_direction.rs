use super::layers::{matching_layer, package_is_in_layer};
use super::support::{edge_is_resolved, finding, import_rule};
use super::support::{package_finding, package_rule, path_excluded};
use super::test_code::InTestCode;
use super::test_files;
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, RuleParams};
use crate::report::Finding;
use crate::scope::PackageNames;
use std::collections::BTreeMap;
use std::collections::BTreeSet;

pub struct PackageDependencyDirection;

impl Rule for PackageDependencyDirection {
    fn id(&self) -> &'static str {
        "package_dependency_direction"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = unlayered(graph, policies, self.id());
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
        findings.extend(super::dependencies::indirect::indirect(
            graph,
            policies,
            self.id(),
            dependency_allowed,
        ));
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
                .any(|target| package_is_in_layer(&to, target));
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
        .filter(|(key, _)| package_is_in_layer(package, key))
        .max_by_key(|(key, _)| key.len())
}

fn unlayered(graph: &ArchGraph, policies: &PolicyIndex, rule_id: &str) -> Vec<Finding> {
    if !policies.config().turns_on(rule_id) {
        return vec![];
    }
    let tests = test_files(graph, policies);
    let mut seen = BTreeSet::new();
    graph
        .packages
        .values()
        .filter_map(|package| {
            let rule = package_rule(policies, package, rule_id)?;
            let layers = &rule.params.layers;
            if !rule.params.exhaustive || layers.value.is_empty() {
                return None;
            }
            let names = PackageNames::new(&layers.directory, package);
            if matching_layer(&names, &layers.value).is_some() {
                return None;
            }
            let file = package.files.iter().find(|p| {
                !tests.contains(p.as_path()) && !path_excluded(p, &rule.params.exclude)
            })?;
            if !seen.insert(graph.shared_id(&package.id)) {
                return None;
            }
            let message = format!("package {} matches no declared layer", package.name);
            let mut item = package_finding(&rule, package, message);
            item.file = Some(file.clone());
            item.line = Some(1);
            Some(item)
        })
        .collect()
}

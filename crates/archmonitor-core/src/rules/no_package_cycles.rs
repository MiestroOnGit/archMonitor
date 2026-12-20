use super::support::{edge_is_resolved, package_finding, package_rule};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub struct NoPackageCycles;

impl Rule for NoPackageCycles {
    fn id(&self) -> &'static str {
        "no_package_cycles"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let adjacency = package_adjacency(graph);
        let cycles = strongly_connected_cycles(&adjacency);
        let mut findings = Vec::new();
        let mut reported = HashSet::new();

        for cycle in cycles {
            let mut members: Vec<&crate::graph::GraphPackage> = cycle
                .iter()
                .filter_map(|id| graph.packages.get(id))
                .collect();
            members.sort_by(|a, b| a.name.cmp(&b.name));
            let Some(subject) = members
                .iter()
                .copied()
                .find(|package| package_rule(policies, package, self.id()).is_some())
            else {
                continue;
            };
            let Some(rule) = package_rule(policies, subject, self.id()) else {
                continue;
            };
            let names: Vec<String> = members.iter().map(|package| package.name.clone()).collect();
            let key = names.join(" -> ");
            if !reported.insert(key.clone()) {
                continue;
            }
            findings.push(package_finding(
                &rule,
                subject,
                format!("package cycle: {key}"),
            ));
        }
        findings
    }
}

fn package_adjacency(graph: &ArchGraph) -> BTreeMap<PackageId, BTreeSet<PackageId>> {
    let mut adjacency: BTreeMap<PackageId, BTreeSet<PackageId>> = graph
        .packages
        .keys()
        .cloned()
        .map(|id| (id, BTreeSet::new()))
        .collect();
    for edge in &graph.edges {
        if edge.from_package == edge.to_package {
            continue;
        }
        if !edge_is_resolved(graph, &edge.from_package)
            || !edge_is_resolved(graph, &edge.to_package)
        {
            continue;
        }
        if rust_module_tree_edge(graph, edge) {
            continue;
        }
        adjacency
            .entry(edge.from_package.clone())
            .or_default()
            .insert(edge.to_package.clone());
    }
    adjacency
}

/// Rust `mod` edges and parent/child module uses are the module tree, not a package cycle.
fn rust_module_tree_edge(graph: &ArchGraph, edge: &crate::graph::ResolvedEdge) -> bool {
    if edge.raw_target.starts_with("mod ") {
        return true;
    }
    let Some(from) = graph.packages.get(&edge.from_package) else {
        return false;
    };
    let Some(to) = graph.packages.get(&edge.to_package) else {
        return false;
    };
    if from.language.as_str() != "rust" || to.language.as_str() != "rust" {
        return false;
    }
    is_ancestor(graph, &edge.from_package, &edge.to_package)
        || is_ancestor(graph, &edge.to_package, &edge.from_package)
}

fn is_ancestor(graph: &ArchGraph, ancestor: &PackageId, node: &PackageId) -> bool {
    let mut current = graph
        .packages
        .get(node)
        .and_then(|package| package.parent.clone());
    while let Some(id) = current {
        if &id == ancestor {
            return true;
        }
        current = graph
            .packages
            .get(&id)
            .and_then(|package| package.parent.clone());
    }
    false
}

fn strongly_connected_cycles(
    adjacency: &BTreeMap<PackageId, BTreeSet<PackageId>>,
) -> Vec<Vec<PackageId>> {
    let mut index = 0;
    let mut stack = Vec::new();
    let mut on_stack = HashSet::new();
    let mut indices = HashMap::new();
    let mut lowlink = HashMap::new();
    let mut cycles = Vec::new();

    for node in adjacency.keys() {
        if !indices.contains_key(node) {
            tarjan(
                node,
                adjacency,
                &mut index,
                &mut stack,
                &mut on_stack,
                &mut indices,
                &mut lowlink,
                &mut cycles,
            );
        }
    }
    cycles
}

fn tarjan(
    node: &PackageId,
    adjacency: &BTreeMap<PackageId, BTreeSet<PackageId>>,
    index: &mut usize,
    stack: &mut Vec<PackageId>,
    on_stack: &mut HashSet<PackageId>,
    indices: &mut HashMap<PackageId, usize>,
    lowlink: &mut HashMap<PackageId, usize>,
    cycles: &mut Vec<Vec<PackageId>>,
) {
    indices.insert(node.clone(), *index);
    lowlink.insert(node.clone(), *index);
    *index += 1;
    stack.push(node.clone());
    on_stack.insert(node.clone());

    if let Some(neighbors) = adjacency.get(node) {
        for neighbor in neighbors {
            if !indices.contains_key(neighbor) {
                tarjan(
                    neighbor, adjacency, index, stack, on_stack, indices, lowlink, cycles,
                );
                let neighbor_low = *lowlink.get(neighbor).unwrap_or(&0);
                let node_low = *lowlink.get(node).unwrap_or(&0);
                lowlink.insert(node.clone(), node_low.min(neighbor_low));
            } else if on_stack.contains(neighbor) {
                let neighbor_index = *indices.get(neighbor).unwrap_or(&0);
                let node_low = *lowlink.get(node).unwrap_or(&0);
                lowlink.insert(node.clone(), node_low.min(neighbor_index));
            }
        }
    }

    if lowlink.get(node) == indices.get(node) {
        let mut component = Vec::new();
        while let Some(member) = stack.pop() {
            on_stack.remove(&member);
            let done = member == *node;
            component.push(member);
            if done {
                break;
            }
        }
        if component.len() > 1 {
            cycles.push(component);
        }
    }
}

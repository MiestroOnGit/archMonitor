mod path;

use super::support::{edge_is_resolved, package_finding, path_excluded, shared_package_rule};
use super::test_paths::InTestCode;
use super::Rule;
use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use archmonitor_plugin_api::PackageId;
use path::shortest_cycle;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Package dependencies, each with the first edge that creates it.
type Adjacency<'a> = BTreeMap<PackageId, BTreeMap<PackageId, &'a ResolvedEdge>>;

pub struct NoPackageCycles;

impl Rule for NoPackageCycles {
    fn id(&self) -> &'static str {
        "no_package_cycles"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut adjacency = package_adjacency(graph, policies);
        let accepted = accept_imports(graph, policies, self.id(), &mut adjacency);
        let cycles = strongly_connected_cycles(&adjacency)
            .into_iter()
            .filter_map(|mut group| {
                group.sort_by(|a, b| {
                    let names = (package_name(graph, a), package_name(graph, b));
                    names.0.cmp(names.1).then_with(|| a.cmp(b))
                });
                let rule = group
                    .iter()
                    .find_map(|id| shared_package_rule(graph, policies, id, self.id()));
                cycle_finding(graph, &adjacency, &group, &rule?.1)
            });
        accepted.into_iter().chain(cycles).collect()
    }
}

/// `group` is sorted by package name.
fn cycle_finding(
    graph: &ArchGraph,
    adjacency: &Adjacency<'_>,
    group: &[PackageId],
    rule: &ResolvedRule,
) -> Option<Finding> {
    let mut stops = shortest_cycle(adjacency, group);
    let start = graph.packages.get(stops.first()?)?;
    stops.push(start.id.clone());
    let names: Vec<&str> = stops.iter().map(|id| package_name(graph, id)).collect();
    let mut message = format!("package cycle: {}", names.join(" -> "));
    let on_path = stops.len() - 1;
    if group.len() > on_path {
        message.push_str(&format!(
            " (shortest of the cycles that tangle {} packages)",
            group.len()
        ));
    }

    let edges = stops
        .windows(2)
        .filter_map(|pair| adjacency.get(&pair[0])?.get(&pair[1]).copied());
    let mut finding = package_finding(rule, start, message);
    finding.related = edges.map(|edge| related_edge(graph, edge)).collect();
    finding.dependencies = dependencies_inside(graph, adjacency, group);
    if let Some(first) = finding.related.first() {
        finding.file = Some(first.file.clone());
        finding.line = first.line;
    }
    Some(finding)
}

/// The dependencies between members of `group`. Each of them is on some cycle.
fn dependencies_inside(
    graph: &ArchGraph,
    adjacency: &Adjacency<'_>,
    group: &[PackageId],
) -> Vec<String> {
    let members: HashSet<&PackageId> = group.iter().collect();
    let mut found = Vec::new();
    for from in group {
        let targets = adjacency.get(from).into_iter().flat_map(BTreeMap::keys);
        for to in targets.filter(|to| members.contains(to)) {
            let (from, to) = (package_name(graph, from), package_name(graph, to));
            found.push(format!("{from} -> {to}"));
        }
    }
    found.sort();
    found
}

fn related_edge(graph: &ArchGraph, edge: &ResolvedEdge) -> RelatedLocation {
    RelatedLocation {
        file: edge.from_file.clone(),
        line: Some(edge.line),
        message: format!(
            "{} depends on {} ({})",
            package_name(graph, &edge.from_package),
            package_name(graph, &edge.to_package),
            edge.raw_target
        ),
    }
}

fn package_name<'a>(graph: &'a ArchGraph, id: &'a PackageId) -> &'a str {
    graph
        .packages
        .get(id)
        .map_or(id.as_str(), |package| package.name.as_str())
}

fn package_adjacency<'a>(graph: &'a ArchGraph, policies: &PolicyIndex) -> Adjacency<'a> {
    let mut adjacency: Adjacency<'a> = graph
        .packages
        .keys()
        .map(|id| (graph.shared_id(id), BTreeMap::new()))
        .collect();
    for edge in &graph.edges {
        if let Some((from, to)) = cycle_dependency(graph, policies, edge) {
            let targets = adjacency.entry(from).or_default();
            targets.entry(to).or_insert(edge);
        }
    }
    adjacency
}

/// The packages that an edge connects, when it can be part of a cycle.
fn cycle_dependency(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    edge: &ResolvedEdge,
) -> Option<(PackageId, PackageId)> {
    let from = graph.shared_id(&edge.from_package);
    let to = graph.shared_id(&edge.to_package);
    let counts = from != to
        && edge_is_resolved(graph, &edge.from_package)
        && edge_is_resolved(graph, &edge.to_package)
        && !rust_module_tree_edge(graph, edge)
        && !edge.is_in_test_code(graph, policies)
        && !is_skipped_import(graph, policies, edge);
    counts.then_some((from, to))
}

/// The config of the package that has the import decides.
fn is_skipped_import(graph: &ArchGraph, policies: &PolicyIndex, edge: &ResolvedEdge) -> bool {
    let from = graph.packages.get(&edge.from_package);
    let policy = from.map(|package| policies.for_package(package));
    let rule = policy.as_ref().and_then(|it| it.rule(NoPackageCycles.id()));
    rule.is_some_and(|rule| {
        edge.type_only && rule.params.skip_type_imports
            || path_excluded(&edge.from_file, &rule.params.exclude)
    })
}

/// Take the dependencies that a comment accepts out of `adjacency`, so other
/// cycles in the same tangle still count. Each accepted import of a cycle becomes
/// a finding, which its comment then suppresses.
fn accept_imports(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    rule_id: &str,
    adjacency: &mut Adjacency<'_>,
) -> Vec<Finding> {
    if graph.accepted_cycle_imports.is_empty() {
        return Vec::new();
    }
    let groups = strongly_connected_cycles(adjacency);
    let in_one_cycle = |from: &PackageId, to: &PackageId| {
        let mut groups = groups.iter();
        groups.any(|group| group.contains(from) && group.contains(to))
    };
    let all = adjacency.clone();
    let mut findings = Vec::new();
    for edge in &graph.edges {
        let place = (edge.from_file.clone(), edge.line);
        if !graph.accepted_cycle_imports.contains(&place) {
            continue;
        }
        let Some((from, to)) = cycle_dependency(graph, policies, edge) else {
            continue;
        };
        let rule = shared_package_rule(graph, policies, &from, rule_id);
        if let Some((package, rule)) = rule.filter(|_| in_one_cycle(&from, &to)) {
            let names = [&from, &to].map(|id| package_name(graph, id));
            let message = format!("import on a package cycle: {}", names.join(" -> "));
            let mut finding = package_finding(&rule, package, message);
            // One more cycle through the import is more than the comment was about.
            finding.dependencies = cycles_through(&all, &from, &to)
                .map(|(from, to)| {
                    let names = [from, to].map(|id| package_name(graph, id));
                    names.join(" -> ")
                })
                .collect();
            finding.dependencies.sort();
            (finding.file, finding.line) = (Some(place.0), Some(place.1));
            findings.push(finding);
        }
        if let Some(targets) = adjacency.get_mut(&from) {
            targets.remove(&to);
        }
    }
    findings
}

/// The dependencies of the cycles that have the one between `from` and `to`.
fn cycles_through<'a>(
    adjacency: &'a Adjacency<'_>,
    from: &'a PackageId,
    to: &'a PackageId,
) -> impl Iterator<Item = (&'a PackageId, &'a PackageId)> {
    let mut backwards: BTreeMap<&PackageId, Vec<&PackageId>> = BTreeMap::new();
    for (source, targets) in adjacency {
        for target in targets.keys() {
            backwards.entry(target).or_default().push(source);
        }
    }
    let after = reachable(to, from, |id| {
        let targets = adjacency.get(id).into_iter();
        targets.flat_map(|targets| targets.keys()).collect()
    });
    let before = reachable(from, to, |id| {
        backwards.get(id).cloned().unwrap_or_default()
    });
    let is_between = move |(source, target): &(&PackageId, &PackageId)| {
        let goes_on = *source != from && after.contains(source);
        goes_on && *target != to && before.contains(target)
    };
    let pairs = adjacency.iter().flat_map(|(source, targets)| {
        let targets = targets.keys();
        targets.map(move |target| (source, target))
    });
    pairs.filter(is_between).chain([(from, to)])
}

/// The packages that `next` leads to from `start`, without going on behind `end`.
fn reachable<'a>(
    start: &'a PackageId,
    end: &PackageId,
    next: impl Fn(&PackageId) -> Vec<&'a PackageId>,
) -> HashSet<&'a PackageId> {
    let mut seen = HashSet::from([start]);
    let mut left = vec![start];
    while let Some(id) = left.pop() {
        if id == end {
            continue;
        }
        let ids = next(id).into_iter();
        left.extend(ids.filter(|id| seen.insert(*id)));
    }
    seen
}

/// Rust `mod` edges and parent/child module uses are the module tree, not a package cycle.
fn rust_module_tree_edge(graph: &ArchGraph, edge: &ResolvedEdge) -> bool {
    let Some(from) = graph.packages.get(&edge.from_package) else {
        return false;
    };
    let Some(to) = graph.packages.get(&edge.to_package) else {
        return false;
    };
    if from.language.as_str() != "rust" || to.language.as_str() != "rust" {
        return false;
    }
    edge.is_rust_mod_declaration(from)
        || is_ancestor(graph, &edge.from_package, &edge.to_package)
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

struct TarjanState {
    index: usize,
    stack: Vec<PackageId>,
    on_stack: HashSet<PackageId>,
    indices: HashMap<PackageId, usize>,
    lowlink: HashMap<PackageId, usize>,
    cycles: Vec<Vec<PackageId>>,
}

fn strongly_connected_cycles(adjacency: &Adjacency<'_>) -> Vec<Vec<PackageId>> {
    let mut state = TarjanState {
        index: 0,
        stack: Vec::new(),
        on_stack: HashSet::new(),
        indices: HashMap::new(),
        lowlink: HashMap::new(),
        cycles: Vec::new(),
    };

    for node in adjacency.keys() {
        if !state.indices.contains_key(node) {
            tarjan(node, adjacency, &mut state);
        }
    }
    state.cycles
}

fn tarjan(node: &PackageId, adjacency: &Adjacency<'_>, state: &mut TarjanState) {
    state.indices.insert(node.clone(), state.index);
    state.lowlink.insert(node.clone(), state.index);
    state.index += 1;
    state.stack.push(node.clone());
    state.on_stack.insert(node.clone());

    if let Some(neighbors) = adjacency.get(node) {
        for neighbor in neighbors.keys() {
            if !state.indices.contains_key(neighbor) {
                tarjan(neighbor, adjacency, state);
                let neighbor_low = *state.lowlink.get(neighbor).unwrap_or(&0);
                let node_low = *state.lowlink.get(node).unwrap_or(&0);
                state
                    .lowlink
                    .insert(node.clone(), node_low.min(neighbor_low));
            } else if state.on_stack.contains(neighbor) {
                let neighbor_index = *state.indices.get(neighbor).unwrap_or(&0);
                let node_low = *state.lowlink.get(node).unwrap_or(&0);
                state
                    .lowlink
                    .insert(node.clone(), node_low.min(neighbor_index));
            }
        }
    }

    if state.lowlink.get(node) == state.indices.get(node) {
        let mut component = Vec::new();
        while let Some(member) = state.stack.pop() {
            state.on_stack.remove(&member);
            let done = member == *node;
            component.push(member);
            if done {
                break;
            }
        }
        if component.len() > 1 {
            state.cycles.push(component);
        }
    }
}

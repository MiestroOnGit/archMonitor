//! Shared traversal for rules that select different units of a dependency graph.
pub(super) mod go;
mod hidden;
pub(super) mod imports;
pub(super) mod independent_packages;
pub(super) mod indirect;
pub(super) mod max_package_fan_in;
pub(super) mod no_file_cycles;
pub(super) mod no_package_cycles;
pub(super) mod no_private_header_leaks;
pub(super) mod no_unresolved_project_imports;
mod cycle_evidence;
mod hidden;
pub(super) mod imports;
pub(super) mod no_base_uses_derived;
pub(super) mod no_file_cycles;
pub(super) mod no_package_cycles;
pub(super) mod no_type_cycles;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::hash::Hash;

pub(super) type DependencyView<N, E> = BTreeMap<N, BTreeMap<N, E>>;

/// Among shortest cycles, prefer the first member of the sorted group.
pub(super) fn shortest_cycle<N: Ord + Clone, E>(
    adjacency: &DependencyView<N, E>,
    group: &[N],
) -> Vec<N> {
    let members = group.iter().collect();
    group
        .iter()
        .filter_map(|start| cycle_through(adjacency, &members, start))
        .min_by_key(Vec::len)
        .unwrap_or_default()
}

/// The shortest way from `start` back to itself without leaving `members`.
/// `start` is listed once, at the front.
fn cycle_through<N: Ord + Clone, E>(
    adjacency: &DependencyView<N, E>,
    members: &BTreeSet<&N>,
    start: &N,
) -> Option<Vec<N>> {
    let mut previous: BTreeMap<&N, &N> = BTreeMap::new();
    let mut queue = VecDeque::from([start]);
    while let Some(current) = queue.pop_front() {
        let targets = adjacency.get(current).into_iter().flat_map(BTreeMap::keys);
        for next in targets.filter(|next| members.contains(next)) {
            if next == start {
                return Some(walk_back(&previous, start, current));
            }
            if !previous.contains_key(next) {
                previous.insert(next, current);
                queue.push_back(next);
            }
        }
    }
    None
}

fn walk_back<N: Ord + Clone>(previous: &BTreeMap<&N, &N>, start: &N, last: &N) -> Vec<N> {
    let mut path = vec![last.clone()];
    let mut current = last;
    while current != start {
        let Some(parent) = previous.get(current) else {
            break;
        };
        path.push((*parent).clone());
        current = parent;
    }
    path.reverse();
    path
}

struct TarjanState<N> {
    index: usize,
    stack: Vec<N>,
    on_stack: HashSet<N>,
    indices: HashMap<N, usize>,
    lowlink: HashMap<N, usize>,
    cycles: Vec<Vec<N>>,
}

pub(super) fn cycles<N: Ord + Clone + Hash, E>(adjacency: &DependencyView<N, E>) -> Vec<Vec<N>> {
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

fn tarjan<N: Ord + Clone + Hash, E>(
    node: &N,
    adjacency: &DependencyView<N, E>,
    state: &mut TarjanState<N>,
) {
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

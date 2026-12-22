//! Turn a tangled group of packages into one cycle a reader can follow.

use super::Adjacency;
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The shortest cycle inside `group`, as the packages in order. Of two cycles
/// of one length, the one through the earlier member wins.
pub(super) fn shortest_cycle(adjacency: &Adjacency, group: &[PackageId]) -> Vec<PackageId> {
    let members: BTreeSet<&PackageId> = group.iter().collect();
    group
        .iter()
        .filter_map(|start| cycle_through(adjacency, &members, start))
        .min_by_key(Vec::len)
        .unwrap_or_default()
}

/// The shortest way from `start` back to itself without leaving `members`.
/// `start` is listed once, at the front.
fn cycle_through(
    adjacency: &Adjacency,
    members: &BTreeSet<&PackageId>,
    start: &PackageId,
) -> Option<Vec<PackageId>> {
    let mut previous: BTreeMap<&PackageId, &PackageId> = BTreeMap::new();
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

fn walk_back(
    previous: &BTreeMap<&PackageId, &PackageId>,
    start: &PackageId,
    last: &PackageId,
) -> Vec<PackageId> {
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

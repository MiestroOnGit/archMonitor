//! Turn a tangled group of packages into one cycle a reader can follow.

use super::Adjacency;
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// The shortest way from `start` back to itself without leaving `group`, as the
/// packages in order. `start` is listed once, at the front.
pub(super) fn shortest_cycle(
    adjacency: &Adjacency,
    group: &[PackageId],
    start: &PackageId,
) -> Vec<PackageId> {
    let group: BTreeSet<&PackageId> = group.iter().collect();
    let mut previous: BTreeMap<&PackageId, &PackageId> = BTreeMap::new();
    let mut queue = VecDeque::from([start]);
    while let Some(current) = queue.pop_front() {
        let targets = adjacency.get(current).into_iter().flat_map(BTreeMap::keys);
        for next in targets.filter(|next| group.contains(next)) {
            if next == start {
                return walk_back(&previous, start, current);
            }
            if !previous.contains_key(next) {
                previous.insert(next, current);
                queue.push_back(next);
            }
        }
    }
    vec![start.clone()]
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

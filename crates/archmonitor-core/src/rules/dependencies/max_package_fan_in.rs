use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::{
    support::{
        edge_is_resolved, package_finding, path_excluded, related_edge, shared_package_rule,
    },
    test_code::InTestCode,
    Rule,
};
use archmonitor_plugin_api::PackageId;
use std::collections::BTreeMap;

pub struct MaxPackageFanIn;

impl Rule for MaxPackageFanIn {
    fn id(&self) -> &'static str {
        "max_package_fan_in"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut incoming: BTreeMap<PackageId, BTreeMap<PackageId, &ResolvedEdge>> = BTreeMap::new();
        for edge in &graph.edges {
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            if graph.is_same_package(&edge.from_package, &edge.to_package)
                || !edge_is_resolved(graph, &edge.to_package)
                || edge.is_in_test_code(graph, policies)
            {
                continue;
            }
            let policy = policies.for_package(from);
            if policy
                .rule(self.id())
                .is_some_and(|r| path_excluded(&edge.from_file, &r.params.exclude))
            {
                continue;
            }
            incoming
                .entry(graph.shared_id(&edge.to_package))
                .or_default()
                .entry(graph.shared_id(&edge.from_package))
                .or_insert(edge);
        }
        incoming
            .into_iter()
            .filter_map(|(target, sources)| {
                let (package, rule) = shared_package_rule(graph, policies, &target, self.id())?;
                let count = sources.len() as u64;
                let max = rule.params.max?;
                if count <= max {
                    return None;
                }
                let msg = format!(
                    "{} other package(s) depend on package {}; maximum fan-in is {max}",
                    count, package.name
                );
                let mut item = package_finding(&rule, package, msg).measured(count, max);
                item.file = graph
                    .shared_packages(&target)
                    .into_iter()
                    .flat_map(|p| &p.files)
                    .find(|p| !path_excluded(p, &rule.params.exclude))
                    .cloned();
                item.file.as_ref()?;
                item.related = sources
                    .values()
                    .map(|edge| related_edge(graph, edge))
                    .collect();
                Some(item)
            })
            .collect()
    }
}

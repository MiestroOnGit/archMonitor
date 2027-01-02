use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::{
    support::{edge_is_resolved, package_finding, package_rule, path_excluded, related_edge},
    test_code::{is_test_file_of, InTestCode},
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
                let (package, rule, file) = target_rule(graph, policies, &target, self.id())?;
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
                item.file = Some(file.clone());
                item.line = Some(1);
                item.related = sources
                    .values()
                    .map(|edge| related_edge(graph, edge))
                    .collect();
                Some(item)
            })
            .collect()
    }
}

fn target_rule<'a>(
    graph: &'a ArchGraph,
    policies: &PolicyIndex,
    target: &PackageId,
    id: &str,
) -> Option<(
    &'a crate::graph::GraphPackage,
    crate::policy::ResolvedRule,
    &'a std::path::PathBuf,
)> {
    graph.shared_packages(target).into_iter().find_map(|p| {
        let rule = package_rule(policies, p, id)?;
        let policy = policies.for_package(p);
        let file = p.files.iter().find(|file| {
            !is_test_file_of(&policy, file) && !path_excluded(file, &rule.params.exclude)
        })?;
        Some((p, rule, file))
    })
}

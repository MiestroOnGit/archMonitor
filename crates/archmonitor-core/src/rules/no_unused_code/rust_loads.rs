//! Loading one source from separate crate roots is intentional. Count
//! direct loads within each root's module tree, even under different aliases.
use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, language_path_rule, related_edge};
use crate::rules::{test_files, Rule};
use archmonitor_plugin_api::{slash_path, LanguageId};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(crate) struct NoDuplicateRustLoads;

type Loads<'a> = BTreeMap<&'a Path, Vec<&'a ResolvedEdge>>;

impl Rule for NoDuplicateRustLoads {
    fn id(&self) -> &'static str {
        "no_duplicate_rust_loads"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if !policies.config().turns_on(self.id()) {
            return Vec::new();
        }
        let tests = test_files(graph, policies);
        let mut loads = Loads::new();
        for edge in &graph.edges {
            let Some(target) = edge.to_file.as_deref() else {
                continue;
            };
            if edge.in_test
                || target == edge.from_file
                || tests.contains(target)
                || tests.contains(edge.from_file.as_path())
            {
                continue;
            }
            if edge.raw_target.starts_with("mod ") || edge.raw_target.starts_with("include!") {
                loads.entry(&edge.from_file).or_default().push(edge);
            }
        }
        let roots = graph
            .packages
            .values()
            .filter(|pkg| pkg.language.as_str() == "rust" && pkg.parent.is_none());
        let mut findings = Vec::new();
        for root in roots {
            findings.extend(
                loads_in(&loads, &root.path)
                    .into_iter()
                    .filter_map(|(file, sites)| {
                        duplicate(graph, policies, file, sites, &root.name)
                    }),
            );
        }
        findings
    }
}

fn loads_in<'a>(loads: &Loads<'a>, root: &'a Path) -> Loads<'a> {
    let mut sites = Loads::new();
    let mut visited = BTreeSet::new();
    let mut queue = vec![root];
    while let Some(file) = queue.pop() {
        if !visited.insert(file) {
            continue;
        }
        for edge in loads.get(file).into_iter().flatten() {
            if let Some(target) = edge.to_file.as_deref() {
                sites.entry(target).or_default().push(edge);
                queue.push(target);
            }
        }
    }
    sites.retain(|_, edges| edges.len() > 1);
    sites
}

fn duplicate(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    file: &Path,
    mut sites: Vec<&ResolvedEdge>,
    root: &str,
) -> Option<Finding> {
    let rule = language_path_rule(
        policies,
        &LanguageId::rust(),
        file,
        NoDuplicateRustLoads.id(),
    )?;
    sites.sort_by_key(|edge| (&edge.from_file, edge.line));
    let repeated = sites[1];
    let mut result = finding(
        NoDuplicateRustLoads.id(),
        rule.severity,
        format!("{} loads {} {} times", root, slash_path(file), sites.len()),
        Some(repeated.from_file.clone()),
        Some(repeated.line),
        Some(root.to_owned()),
        None,
    );
    result.related = sites
        .into_iter()
        .enumerate()
        .filter(|(index, _)| *index != 1)
        .map(|(_, edge)| related_edge(graph, edge))
        .collect();
    Some(result)
}

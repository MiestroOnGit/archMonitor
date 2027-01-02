use super::{cycles, shortest_cycle, DependencyView};
use crate::graph::{ArchGraph, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use crate::rules::{
    support::{finding, import_rule},
    test_code::InTestCode,
    Rule,
};
use archmonitor_plugin_api::slash_path;
use std::path::Path;

pub struct NoFileCycles;
type Files<'a> = DependencyView<&'a Path, &'a ResolvedEdge>;

impl Rule for NoFileCycles {
    fn id(&self) -> &'static str {
        "no_file_cycles"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut open = Files::new();
        let mut accepted = Vec::new();
        for edge in &graph.edges {
            let Some(to) = edge.to_file.as_deref() else {
                continue;
            };
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            if !matches!(
                from.language.as_str(),
                "javascript" | "typescript" | "python" | "c" | "cpp"
            ) || edge.from_file == to
                || !graph.is_same_package(&edge.from_package, &edge.to_package)
            {
                continue;
            }
            let Some(rule) = import_rule(policies, from, &edge.from_file, self.id()) else {
                continue;
            };
            if (edge.type_only && rule.params.skip_type_imports)
                || edge.is_in_test_code(graph, policies)
            {
                continue;
            }
            if graph
                .accepted_file_cycles
                .contains(&(edge.from_file.clone(), edge.line))
            {
                accepted.push((edge, to, rule));
            } else {
                open.entry(&edge.from_file)
                    .or_default()
                    .entry(to)
                    .or_insert(edge);
            }
        }
        let mut findings = accepted_findings(&open, accepted);
        for mut group in cycles(&open) {
            group.sort();
            let mut path = shortest_cycle(&open, &group);
            path.push(path[0]);
            let edge = open[path[0]][path[1]];
            let from = &graph.packages[&edge.from_package];
            let Some(rule) = import_rule(policies, from, &edge.from_file, self.id()) else {
                continue;
            };
            let names: Vec<_> = path.iter().map(|p| slash_path(p)).collect();
            let mut item = report(edge, &rule, format!("file cycle: {}", names.join(" -> ")));
            item.related = path
                .windows(2)
                .map(|pair| {
                    let step = open[pair[0]][pair[1]];
                    RelatedLocation {
                        file: step.from_file.clone(),
                        line: Some(step.line),
                        message: format!("imports {}", slash_path(pair[1])),
                    }
                })
                .collect();
            item.dependencies = dependencies(&open, &group);
            findings.push(item);
        }
        findings
    }
}

fn report(edge: &ResolvedEdge, rule: &ResolvedRule, message: String) -> Finding {
    finding(
        &rule.id,
        rule.severity,
        message,
        Some(edge.from_file.clone()),
        Some(edge.line),
        None,
        None,
    )
}

// A comment on a chain that never closes must still get an unused-comment note.
fn accepted_findings<'a>(
    open: &Files<'a>,
    accepted: Vec<(&'a ResolvedEdge, &'a Path, ResolvedRule)>,
) -> Vec<Finding> {
    if accepted.is_empty() {
        return vec![];
    }
    let mut all = open.clone();
    for (edge, to, _) in &accepted {
        all.entry(&edge.from_file).or_default().insert(to, edge);
    }
    let groups = cycles(&all);
    accepted
        .into_iter()
        .filter(|(edge, to, _)| {
            groups
                .iter()
                .any(|g| g.contains(&edge.from_file.as_path()) && g.contains(to))
        })
        .map(|(edge, to, rule)| {
            report(
                edge,
                &rule,
                format!(
                    "import on a file cycle: {} -> {}",
                    slash_path(&edge.from_file),
                    slash_path(to)
                ),
            )
        })
        .collect()
}

fn dependencies(open: &Files<'_>, group: &[&Path]) -> Vec<String> {
    let mut edges = Vec::new();
    for file in group {
        for to in open[file].keys().filter(|p| group.binary_search(p).is_ok()) {
            edges.push(format!("{} -> {}", slash_path(file), slash_path(to)));
        }
    }
    edges
}

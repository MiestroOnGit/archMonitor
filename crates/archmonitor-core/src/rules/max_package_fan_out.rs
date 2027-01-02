use super::support::{
    edge_is_resolved, package_finding, path_excluded, resolved_max, shared_package_rule,
};
use super::test_code::InTestCode;
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub struct MaxPackageFanOut;

/// What a package depends on, and the files with the imports that count.
#[derive(Default)]
struct FanOut<'a> {
    targets: BTreeSet<PackageId>,
    importers: BTreeSet<&'a Path>,
}

impl FanOut<'_> {
    /// The file that a finding names. The first file of the package may be one
    /// that the rule leaves out.
    fn checked_file(&self, package: &GraphPackage, rule: &ResolvedRule) -> Option<PathBuf> {
        let files = package.files.iter().map(|file| file.as_path());
        let mut checked = files
            .chain(self.importers.iter().copied())
            .filter(|file| !path_excluded(file, &rule.params.exclude));
        checked.next().map(Path::to_path_buf)
    }
}

impl Rule for MaxPackageFanOut {
    fn id(&self) -> &'static str {
        "max_package_fan_out"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut fan_out: BTreeMap<PackageId, FanOut<'_>> = BTreeMap::new();
        for edge in &graph.edges {
            let from = graph.shared_id(&edge.from_package);
            let to = graph.shared_id(&edge.to_package);
            let counts = from != to
                && edge_is_resolved(graph, &to)
                && !edge.is_in_test_code(graph, policies)
                && !is_excluded_import(graph, policies, edge);
            if counts {
                let found = fan_out.entry(from).or_default();
                found.targets.insert(to);
                found.importers.insert(&edge.from_file);
            }
        }

        let mut findings = Vec::new();
        for (id, found) in &fan_out {
            let Some((package, rule)) = shared_package_rule(graph, policies, id, self.id()) else {
                continue;
            };
            let max = resolved_max(&rule.params, 12);
            let count = found.targets.len() as u64;
            if count > max {
                let message = format!(
                    "package {} depends on {count} other package(s); maximum fan-out is {max}",
                    package.name
                );
                let mut finding = package_finding(&rule, package, message).measured(count, max);
                finding.file = found.checked_file(package, &rule).or(finding.file);
                add_manifest_lines(&mut finding, package, graph, found);
                findings.push(finding);
            }
        }
        findings
    }
}

/// Whether the rule leaves out the file with the import. The config of the
/// package that has the import decides.
fn is_excluded_import(graph: &ArchGraph, policies: &PolicyIndex, edge: &ResolvedEdge) -> bool {
    let from = graph.packages.get(&edge.from_package);
    let policy = from.map(|package| policies.for_package(package));
    let rule = policy
        .as_ref()
        .and_then(|it| it.rule(MaxPackageFanOut.id()));
    rule.is_some_and(|rule| path_excluded(&edge.from_file, &rule.params.exclude))
}

fn add_manifest_lines(
    finding: &mut Finding,
    package: &GraphPackage,
    graph: &ArchGraph,
    found: &FanOut<'_>,
) {
    let id = &package.id;
    if package.language.as_str() == "manifest" {
        finding.related = graph
            .edges
            .iter()
            .filter(|edge| {
                edge.from_package == *id
                    && found.targets.contains(&edge.to_package)
                    && !edge.in_test
            })
            .map(|edge| super::support::related_edge(graph, edge))
            .collect();
        finding.line = finding.related.first().and_then(|place| place.line);
    }
}

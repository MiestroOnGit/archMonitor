use super::cycle_evidence::Evidence;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::{support::import_rule, test_code::InTestCode, Rule};
use archmonitor_plugin_api::slash_path;

pub struct NoFileCycles;
impl Rule for NoFileCycles {
    fn id(&self) -> &'static str {
        "no_file_cycles"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut evidence = Evidence::new(self.id(), "file", "imports");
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
            let accepted = graph
                .accepted_file_cycles
                .contains(&(edge.from_file.clone(), edge.line));
            evidence.add(
                edge.from_file.as_path(),
                to,
                &edge.from_file,
                edge.line,
                rule.severity,
                accepted,
            );
        }
        evidence.findings(slash_path)
    }
}

use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, language_path_rule, resolved_max};
use crate::rules::Rule;
use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct MaxTypesPerFile;

impl Rule for MaxTypesPerFile {
    fn id(&self) -> &'static str {
        "max_types_per_file"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let counts = top_level_type_counts(graph);
        let mut findings = Vec::new();
        for file in &graph.files {
            let Some(rule) = language_path_rule(policies, &file.language, &file.path, self.id())
            else {
                continue;
            };
            let max = resolved_max(&rule.params, 8);
            let count = counts.get(&file.path).copied().unwrap_or(0);
            if count > max {
                findings.push(
                    finding(
                        self.id(),
                        rule.severity,
                        format!(
                            "file {} contains {count} top-level type(s); maximum is {max}",
                            file.path.display()
                        ),
                        Some(file.path.clone()),
                        None,
                        None,
                        None,
                    )
                    .measured(count, max),
                );
            }
        }
        findings
    }
}

fn top_level_type_counts(graph: &ArchGraph) -> BTreeMap<PathBuf, u64> {
    let mut counts = BTreeMap::new();
    for ty in graph.types.values() {
        if ty.is_nested || ty.parent_type.is_some() {
            continue;
        }
        *counts.entry(ty.file.clone()).or_default() += 1;
    }
    counts
}

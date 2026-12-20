use super::support::{finding, language_path_rule, resolved_max};
use super::Rule;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;

pub struct MaxLinesPerFile;

impl Rule for MaxLinesPerFile {
    fn id(&self) -> &'static str {
        "max_lines_per_file"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for file in &graph.files {
            let Some(rule) = language_path_rule(policies, &file.language, &file.path, self.id())
            else {
                continue;
            };
            let max = resolved_max(&rule.params, 400);
            if u64::from(file.line_count) > max {
                findings.push(finding(
                    self.id(),
                    rule.severity,
                    format!(
                        "file {} has {} line(s); maximum is {max}",
                        file.path.display(),
                        file.line_count
                    ),
                    Some(file.path.clone()),
                    None,
                    None,
                    None,
                ));
            }
        }
        findings
    }
}

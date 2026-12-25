use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, language_path_rule, resolved_max};
use crate::rules::Rule;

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
            let counted = counted_lines(file, rule.params.skip_comments);
            if u64::from(counted) > max {
                findings.push(
                    finding(
                        self.id(),
                        rule.severity,
                        format!(
                            "file {} has {} line(s); maximum is {max}",
                            file.path.display(),
                            counted
                        ),
                        Some(file.path.clone()),
                        None,
                        None,
                        None,
                    )
                    .measured(u64::from(counted), max),
                );
            }
        }
        findings
    }
}

fn counted_lines(file: &crate::graph::GraphFile, skip_comments: bool) -> u32 {
    if skip_comments {
        file.code_line_count
    } else {
        file.line_count
    }
}

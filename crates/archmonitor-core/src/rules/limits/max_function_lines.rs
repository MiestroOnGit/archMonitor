use crate::graph::{ArchGraph, GraphFunction};
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, language_path_rule, resolved_max, skip_function_language};
use crate::rules::Rule;

pub struct MaxFunctionLines;

impl Rule for MaxFunctionLines {
    fn id(&self) -> &'static str {
        "max_function_lines"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        function_limit_findings(
            graph,
            policies,
            self.id(),
            80,
            |function| u64::from(function.line_count),
            |function, value, max| {
                format!(
                    "function {} has {value} line(s); maximum is {max}",
                    function.name
                )
            },
        )
    }
}

pub(crate) fn function_limit_findings(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    rule_id: &str,
    default_max: u64,
    value_of: impl Fn(&GraphFunction) -> u64,
    message: impl Fn(&GraphFunction, u64, u64) -> String,
) -> Vec<Finding> {
    let mut findings = Vec::new();
    for function in &graph.functions {
        if skip_function_language(&function.language) {
            continue;
        }
        let Some(rule) = language_path_rule(policies, &function.language, &function.file, rule_id)
        else {
            continue;
        };
        let max = resolved_max(&rule.params, default_max);
        let value = value_of(function);
        if value > max {
            let mut finding = finding(
                rule_id,
                rule.severity,
                message(function, value, max),
                Some(function.file.clone()),
                Some(function.line),
                None,
                None,
            )
            .measured(value, max);
            finding.scope.clone_from(&function.scope);
            findings.push(finding);
        }
    }
    findings
}

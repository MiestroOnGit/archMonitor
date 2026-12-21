use super::max_function_lines::function_limit_findings;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::Rule;

pub struct MaxCyclomaticComplexity;

impl Rule for MaxCyclomaticComplexity {
    fn id(&self) -> &'static str {
        "max_cyclomatic_complexity"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        function_limit_findings(
            graph,
            policies,
            self.id(),
            15,
            |function| u64::from(function.cyclomatic_complexity),
            |function, value, max| {
                format!(
                    "function {} has cyclomatic complexity {value}; maximum is {max}",
                    function.name
                )
            },
        )
    }
}

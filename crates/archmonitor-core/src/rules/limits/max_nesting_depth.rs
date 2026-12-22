use super::max_function_lines::function_limit_findings;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::Rule;

pub struct MaxNestingDepth;

impl Rule for MaxNestingDepth {
    fn id(&self) -> &'static str {
        "max_nesting_depth"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        function_limit_findings(
            graph,
            policies,
            self.id(),
            4,
            |function| u64::from(function.nesting_depth),
            |function, value, max| {
                format!(
                    "function {} nests {value} level(s); maximum is {max}",
                    function.name
                )
            },
        )
    }
}

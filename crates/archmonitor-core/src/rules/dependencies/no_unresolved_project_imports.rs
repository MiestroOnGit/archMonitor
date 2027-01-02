use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::{
    support::{finding, import_rule},
    test_code::InTestCode,
    Rule,
};

pub struct NoUnresolvedProjectImports;

impl Rule for NoUnresolvedProjectImports {
    fn id(&self) -> &'static str {
        "no_unresolved_project_imports"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        graph
            .unresolved
            .iter()
            .filter_map(|item| {
                let from = graph.packages.get(item.from_package.as_ref()?)?;
                let rule = import_rule(policies, from, &item.from_file, self.id())?;
                if rule.params.skip_tests && item.is_in_test_code(graph, policies) {
                    return None;
                }
                let target = &item.target;
                // A shared first segment such as com is not enough to identify a project library.
                let local = !item.external
                    && !matches!(from.language.as_str(), "java" | "kotlin" | "csharp");
                if !local
                    && !rule
                        .params
                        .project_prefixes
                        .iter()
                        .any(|p| below(target, p))
                {
                    return None;
                }
                Some(finding(
                    self.id(),
                    rule.severity,
                    format!("cannot resolve project import {target}"),
                    Some(item.from_file.clone()),
                    Some(item.line),
                    Some(from.name.clone()),
                    None,
                ))
            })
            .collect()
    }
}

fn below(target: &str, prefix: &str) -> bool {
    target.strip_prefix(prefix).is_some_and(|rest| {
        rest.is_empty() || prefix.ends_with(['/', ':', '.']) || rest.starts_with(['/', ':', '.'])
    })
}

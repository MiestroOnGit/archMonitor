use crate::rules::{
    support::{finding, import_rule},
    test_code::is_test_file_of,
    Rule,
};
use crate::{
    graph::ArchGraph,
    policy::{PolicyIndex, ResolvedRule},
    report::Finding,
};
use archmonitor_plugin_api::GoSite;

fn check(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    id: &str,
    message: impl Fn(&GoSite, &ResolvedRule) -> Option<String>,
) -> Vec<Finding> {
    graph
        .go
        .iter()
        .filter_map(|fact| {
            let package = graph.packages.get(&fact.package)?;
            let rule = import_rule(policies, package, &fact.file, id)?;
            if is_test_file_of(&policies.for_package(package), &fact.file) {
                return None;
            }
            Some(finding(
                id,
                rule.severity,
                message(&fact.site, &rule)?,
                Some(fact.file.clone()),
                Some(fact.line),
                Some(package.name.clone()),
                None,
            ))
        })
        .collect()
}

pub struct NoGoBlankImports;
impl Rule for NoGoBlankImports {
    fn id(&self) -> &'static str {
        "no_go_blank_imports"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        check(graph, policies, self.id(), |site, _| {
            if let GoSite::BlankImport { path, main: false } = site {
                Some(format!("blank import of {path} outside package main"))
            } else {
                None
            }
        })
    }
}

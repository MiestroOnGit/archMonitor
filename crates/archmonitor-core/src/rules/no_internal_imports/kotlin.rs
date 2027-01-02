//! A wildcard import may make an internal type available alongside public
//! declarations. Only a resolved use proves which type the caller depends on.
use crate::graph::ArchGraph;
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use crate::rules::support::{finding, import_rule};
use archmonitor_plugin_api::VisibilityFact;
use std::collections::HashSet;
use std::path::Path;

pub(super) type Reported<'a> = HashSet<(&'a Path, &'a str)>;

pub(super) fn imported<'a>(
    graph: &'a ArchGraph,
    target: &crate::graph::GraphPackage,
    raw: &str,
    rule: &ResolvedRule,
) -> Option<&'a VisibilityFact> {
    if !rule.params.kotlin_internal || target.language.as_str() != "kotlin" {
        return None;
    }
    internal(graph, raw).filter(|symbol| symbol.qualified_name.len() > target.name.len())
}

fn internal<'a>(graph: &'a ArchGraph, mut name: &str) -> Option<&'a VisibilityFact> {
    loop {
        if let Some(symbol) = graph.kotlin_internal.get(name) {
            return Some(symbol);
        }
        name = name.rsplit_once('.')?.0;
    }
}

pub(super) fn type_uses<'a>(
    graph: &'a ArchGraph,
    policies: &PolicyIndex,
    mut reported: Reported<'a>,
) -> Vec<Finding> {
    let mut findings = vec![];
    if graph.kotlin_internal.is_empty() {
        return findings;
    }
    for edge in &graph.type_uses {
        let target = &graph.types[&edge.target];
        if target.language.as_str() != "kotlin" {
            continue;
        }
        let Some(symbol) = internal(graph, &target.qualified_name) else {
            continue;
        };
        let Some(owner) = graph.types.get(&edge.owner) else {
            continue;
        };
        if graph.is_same_package(&owner.package_id, &target.package_id) {
            continue;
        }
        let Some(package) = graph.packages.get(&owner.package_id) else {
            continue;
        };
        let Some(rule) = import_rule(policies, package, &edge.file, "no_internal_imports") else {
            continue;
        };
        if rule.params.kotlin_internal && reported.insert((&edge.file, &symbol.qualified_name)) {
            findings.push(report(&rule, symbol, &edge.file, edge.line));
        }
    }
    findings
}

pub(super) fn report(
    rule: &ResolvedRule,
    symbol: &VisibilityFact,
    file: &Path,
    line: u32,
) -> Finding {
    let mut item = finding(
        &rule.id,
        rule.severity,
        format!("uses Kotlin internal declaration {}", symbol.qualified_name),
        Some(file.to_path_buf()),
        Some(line),
        None,
        None,
    );
    item.related.push(RelatedLocation {
        file: symbol.file.clone(),
        line: Some(symbol.line),
        message: "declared internal here".into(),
    });
    item
}

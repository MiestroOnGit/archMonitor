//! Trace a direction or independence policy from its own production imports.
use super::imports::{path_to, Imports, Step};
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, ResolvedRule, RuleParams};
use crate::report::Finding;
use crate::rules::support::{finding, package_rule, related_edge};
use archmonitor_plugin_api::PackageId;
use std::collections::{BTreeMap, HashSet};

type Allowed = fn(&GraphPackage, &GraphPackage, &RuleParams) -> bool;

pub(in crate::rules) fn indirect(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    id: &str,
    allowed: Allowed,
) -> Vec<Finding> {
    if !policies.config().turns_on(id) {
        return Vec::new();
    }
    let origins: BTreeMap<_, _> = graph
        .packages
        .iter()
        .filter_map(|(key, p)| {
            let rule = package_rule(policies, p, id)?;
            rule.params.indirect.then_some((key, rule))
        })
        .collect();
    if origins.is_empty() {
        return Vec::new();
    }
    let empty = Default::default();
    let accepted = graph.accepted_indirect.get(id).unwrap_or(&empty);
    let imports = Imports::new(id, graph, policies, accepted);
    let mut starts: BTreeMap<&PackageId, Vec<Step>> = BTreeMap::new();
    for (index, import) in imports.all.iter().enumerate() {
        let Some(rule) = origins.get(&import.edge.from_package) else {
            continue;
        };
        if import.from != import.to && !(import.in_test && rule.params.skip_tests) {
            starts
                .entry(&import.edge.from_package)
                .or_default()
                .push(Step {
                    import: index,
                    previous: None,
                });
        }
    }
    let mut findings = Vec::new();
    for (_, steps) in starts {
        let key = &imports.all[steps[0].import].edge.from_package;
        let rule = &origins[key];
        findings.extend(paths(&imports, rule, steps, allowed));
    }
    findings
}

fn paths(
    imports: &Imports,
    rule: &ResolvedRule,
    mut steps: Vec<Step>,
    allowed: Allowed,
) -> Vec<Finding> {
    let mut seen = HashSet::new();
    let mut reported = HashSet::new();
    let mut found = Vec::new();
    let source = &imports.all[steps[0].import].from;
    let from = &imports.graph.packages[source];
    // Keep an accepted route separate so a longer open route can still be reported.
    let mut comments = Vec::new();
    let mut here = 0;
    while let Some(step) = steps.get(here) {
        let import = &imports.all[step.import];
        let comment = step
            .previous
            .and_then(|i| comments[i])
            .or(import.is_accepted.then_some(step.import));
        comments.push(comment);
        let index = here;
        here += 1;
        if &import.to == source {
            continue;
        }
        let to = &imports.graph.packages[&import.to];
        if import.from != import.to
            && step.previous.is_some()
            && !allowed(from, to, &rule.params)
            && reported.insert((&import.to, comment))
        {
            let path = path_to(&steps, index);
            let first = imports.all[comment.unwrap_or(path[0])].edge;
            let msg = format!(
                "package {} may not reach package {} through other imports",
                from.name, to.name
            );
            let mut hit = finding(
                &rule.id,
                rule.severity,
                msg,
                Some(first.from_file.clone()),
                Some(first.line),
                Some(from.name.clone()),
                None,
            );
            hit.related = path
                .iter()
                .map(|i| related_edge(imports.graph, imports.all[*i].edge))
                .collect();
            found.push(hit);
        }
        let next = import
            .targets
            .iter()
            .filter(|place| seen.insert((**place, comment)))
            .flat_map(|place| &imports.at[*place]);
        let next = next.filter(|i| !(rule.params.skip_tests && imports.all[**i].in_test));
        steps.extend(next.map(|i| Step {
            import: *i,
            previous: Some(index),
        }));
    }
    found
}

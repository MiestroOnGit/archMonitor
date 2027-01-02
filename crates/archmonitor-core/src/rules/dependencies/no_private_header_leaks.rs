use super::imports::{path_to, Imports, Step};
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;
use crate::rules::support::{
    finding, header_in_include_or_root, import_rule, internal_names_for, path_has_internal_name,
    related_edge,
};
use crate::rules::Rule;
use archmonitor_plugin_api::slash_path;
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

pub struct NoPrivateHeaderLeaks;

impl Rule for NoPrivateHeaderLeaks {
    fn id(&self) -> &'static str {
        "no_private_header_leaks"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if !policies.config().turns_on(self.id()) {
            return vec![];
        }
        let empty = Default::default();
        let accepted = graph.accepted_indirect.get(self.id()).unwrap_or(&empty);
        let imports = Imports::new(self.id(), graph, policies, accepted);
        let mut roots = BTreeMap::new();
        for (i, import) in imports.all.iter().enumerate() {
            let edge = import.edge;
            let from = &graph.packages[&edge.from_package];
            if !public(policies, from, &edge.from_file) {
                continue;
            }
            let Some(rule) = import_rule(policies, from, &edge.from_file, self.id()) else {
                continue;
            };
            let (_, steps) = roots
                .entry(&edge.from_file)
                .or_insert_with(|| (rule, Vec::new()));
            steps.push(Step {
                import: i,
                previous: None,
            });
        }
        roots
            .into_values()
            .flat_map(|(rule, steps)| leaks(&imports, &rule, steps))
            .collect()
    }
}

fn public(policies: &PolicyIndex, pkg: &GraphPackage, path: &Path) -> bool {
    if !matches!(pkg.language.as_str(), "c" | "cpp") || !header_in_include_or_root(pkg, path) {
        return false;
    }
    let names = internal_names_for(&pkg.language, &policies.for_package(pkg));
    !path_has_internal_name(path, &names)
}

fn leaks(imports: &Imports, rule: &ResolvedRule, mut steps: Vec<Step>) -> Vec<Finding> {
    let start = &imports.all[steps[0].import];
    let graph = imports.graph;
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut comments = Vec::new();
    let mut here = 0;
    while let Some(step) = steps.get(here) {
        let index = here;
        here += 1;
        let import = &imports.all[step.import];
        let comment = step
            .previous
            .and_then(|i| comments[i])
            .or(import.is_accepted.then_some(step.import));
        comments.push(comment);
        let Some(file) = import.edge.to_file.as_deref() else {
            continue;
        };
        if (import.in_test && rule.params.skip_tests) || !seen.insert((file, comment)) {
            continue;
        }
        let target = &graph.packages[&import.edge.to_package];
        let same = start.from == import.to;
        if !public(imports.policies, target, file)
            && ((same && step.previous.is_none()) || (!same && rule.params.indirect))
        {
            let path = path_to(&steps, index);
            let first = imports.all[comment.unwrap_or(path[0])].edge;
            let mut hit = finding(
                &rule.id,
                rule.severity,
                format!(
                    "public header {} exposes private file {}",
                    slash_path(&start.edge.from_file),
                    slash_path(file)
                ),
                Some(first.from_file.clone()),
                Some(first.line),
                Some(graph.packages[&start.edge.from_package].name.clone()),
                None,
            );
            hit.related = path
                .iter()
                .map(|i| related_edge(graph, imports.all[*i].edge))
                .collect();
            found.push(hit);
        }
        if !rule.params.indirect {
            continue;
        }
        // Only follow the included file, never the implementation behind its header.
        let next = import
            .targets
            .iter()
            .flat_map(|place| &imports.at[*place])
            .filter(|i| imports.all[**i].edge.from_file == file);
        steps.extend(next.map(|i| Step {
            import: *i,
            previous: Some(index),
        }));
    }
    found
}

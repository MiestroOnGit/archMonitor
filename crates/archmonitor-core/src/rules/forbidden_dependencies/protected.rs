use super::{library_target, names_library, LibraryGlobs};
use crate::config::ProtectedTarget;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;
use crate::rules::{
    support::{finding, import_rule, subject_matches_glob},
    test_code::InTestCode,
    Rule,
};
use crate::scope::PackageNames;
use std::path::Path;

pub struct ProtectedDependencies;
impl Rule for ProtectedDependencies {
    fn id(&self) -> &'static str {
        "protected_dependencies"
    }
    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if !policies.config().turns_on(self.id()) {
            return vec![];
        }
        let mut hits = Vec::new();
        for edge in &graph.edges {
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            let Some(to) = graph.packages.get(&edge.to_package) else {
                continue;
            };
            if graph.is_same_package(&from.id, &to.id) || edge.is_rust_mod_declaration(from) {
                continue;
            }
            let Some(rule) = import_rule(policies, from, &edge.from_file, self.id()) else {
                continue;
            };
            if rule.params.skip_tests && edge.is_in_test_code(graph, policies) {
                continue;
            }
            let targets = &rule.params.targets;
            let names = PackageNames::new(&targets.directory, to);
            let mut protected = targets.value.iter().filter(|t| {
                t.to.as_ref()
                    .is_some_and(|p| subject_matches_glob(p, &names))
            });
            if let Some(target) = protected.find(|t| !allowed(t, from, &targets.directory)) {
                hits.push(violation(
                    from,
                    &rule,
                    &edge.from_file,
                    edge.line,
                    &to.name,
                    target,
                ));
            }
        }
        let mut globs = LibraryGlobs::default();
        for item in graph.libraries() {
            let Some(from) = item
                .from_package
                .as_ref()
                .and_then(|key| graph.packages.get(key))
            else {
                continue;
            };
            let Some(rule) = import_rule(policies, from, &item.from_file, self.id()) else {
                continue;
            };
            if rule.params.skip_tests && item.is_in_test_code(graph, policies) {
                continue;
            }
            let targets = &rule.params.targets;
            let library = library_target(item);
            let target = targets.value.iter().find(|t| {
                let glob = t
                    .external
                    .as_ref()
                    .and_then(|p| globs.get(p, &from.language));
                glob.is_some_and(|g| names_library(g, library, &from.language))
                    && !allowed(t, from, &targets.directory)
            });
            if let Some(t) = target {
                hits.push(violation(
                    from,
                    &rule,
                    &item.from_file,
                    item.line,
                    library,
                    t,
                ));
            }
        }
        hits
    }
}

fn allowed(target: &ProtectedTarget, from: &GraphPackage, dir: &Path) -> bool {
    let names = PackageNames::new(dir, from);
    let candidates = [names.name.as_ref(), names.id.as_ref(), &names.path];
    target.allow.iter().any(|p| {
        candidates.iter().any(|name| {
            let Some(rest) = name.strip_prefix(p) else {
                return false;
            };
            rest.is_empty()
                || target.include_children
                    && (rest.starts_with("::") || rest.starts_with(['/', '.']))
        })
    })
}

fn violation(
    from: &GraphPackage,
    rule: &ResolvedRule,
    file: &Path,
    line: u32,
    name: &str,
    target: &ProtectedTarget,
) -> Finding {
    let message = format!(
        "package {} may not import {name} (allowed packages: {})",
        from.name,
        target.allow.join(", ")
    );
    finding(
        &rule.id,
        rule.severity,
        message,
        Some(file.to_path_buf()),
        Some(line),
        Some(from.name.clone()),
        None,
    )
}

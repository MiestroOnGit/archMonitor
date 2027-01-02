//! Pairs with `indirect: true`: paths from one package to another, or to a
//! library, through the rest of the project.

mod accepted;
use crate::rules::dependencies::imports;
mod paths;
mod search;

use super::LibraryGlobs;
use crate::config::ForbiddenDependency;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::package_rule;
use crate::scope::Scoped;
use imports::Imports;
use paths::{libraries, Paths};
use search::Search;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// The paths that no comment accepts, and the comments that accept one. A path does not
/// go through an import that is `accepted`, so another way is still found.
pub(super) fn findings(
    rule_id: &str,
    graph: &ArchGraph,
    policies: &PolicyIndex,
    accepted: &BTreeSet<(PathBuf, u32)>,
    globs: &mut LibraryGlobs,
) -> Vec<Finding> {
    let pairs = indirect_pairs(rule_id, graph, policies);
    if pairs.is_empty() {
        return Vec::new();
    }
    let mut imports = Imports::new(rule_id, graph, policies, accepted);
    let mut findings = Vec::new();
    for pair in &pairs {
        let libraries = libraries(&mut imports, pair, globs);
        let paths = Paths::new(&imports, pair, libraries);
        let search = Search::new(&paths);
        for starts in paths.starts().values() {
            findings.extend(search.findings_from(starts));
        }
        findings.extend(accepted::findings(&paths));
    }
    findings
}

/// The pairs that ask for paths, each once.
fn indirect_pairs(
    rule_id: &str,
    graph: &ArchGraph,
    policies: &PolicyIndex,
) -> Vec<Scoped<ForbiddenDependency>> {
    let mut pairs: Vec<Scoped<ForbiddenDependency>> = Vec::new();
    for package in graph.packages.values() {
        let Some(rule) = package_rule(policies, package, rule_id) else {
            continue;
        };
        let forbidden = &rule.params.forbidden;
        for pair in forbidden.value.iter().filter(|pair| pair.indirect) {
            let is_known = |known: &Scoped<ForbiddenDependency>| {
                known.directory == forbidden.directory && known.value == *pair
            };
            if !pairs.iter().any(is_known) {
                pairs.push(Scoped::new(&forbidden.directory, pair.clone()));
            }
        }
    }
    pairs
}

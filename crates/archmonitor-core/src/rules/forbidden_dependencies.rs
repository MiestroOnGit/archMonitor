mod indirect;
pub(super) mod protected;

use super::support::{edge_is_resolved, finding, import_rule, subject_matches_glob};
use super::test_code::InTestCode;
use super::Rule;
use crate::config::Severity;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;
use crate::scope::PackageNames;
use archmonitor_plugin_api::{LanguageId, UnresolvedDependency};
use globset::{Glob, GlobMatcher};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

pub struct ForbiddenDependencies;

impl Rule for ForbiddenDependencies {
    fn id(&self) -> &'static str {
        "forbidden_dependencies"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for edge in &graph.edges {
            if let Some(finding) = forbidden_edge_finding(self.id(), graph, policies, edge) {
                findings.push(finding);
            }
        }
        // A frontend may take `com.fasterxml` for a missing part of a `com.example`
        // project, so every unresolved name counts, not only the external ones.
        let mut globs = LibraryGlobs::default();
        findings.extend(graph.libraries().filter_map(|item| {
            forbidden_library_finding(self.id(), graph, policies, item, &mut globs)
        }));
        findings.extend(indirect::findings(
            self.id(),
            graph,
            policies,
            &graph.accepted_paths,
            &mut globs,
        ));
        findings
    }
}

/// The forbidden paths if comments accept only the imports in `accepted`.
pub(crate) fn open_paths(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    accepted: &BTreeSet<(PathBuf, u32)>,
) -> Vec<Finding> {
    let rule_id = ForbiddenDependencies.id();
    let mut globs = LibraryGlobs::default();
    let mut findings = indirect::findings(rule_id, graph, policies, accepted, &mut globs);
    findings.retain(|finding| !finding.accepts_path && finding.severity != Severity::Off);
    findings
}

fn forbidden_edge_finding(
    rule_id: &str,
    graph: &ArchGraph,
    policies: &PolicyIndex,
    edge: &crate::graph::ResolvedEdge,
) -> Option<Finding> {
    if !edge_is_resolved(graph, &edge.to_package) {
        return None;
    }
    let from = graph.packages.get(&edge.from_package)?;
    let to = graph.packages.get(&edge.to_package)?;
    let is_same_package = graph.is_same_package(&edge.from_package, &edge.to_package);
    if is_same_package || edge.is_rust_mod_declaration(from) {
        return None;
    }
    let rule = import_rule(policies, from, &edge.from_file, rule_id)?;
    if rule.params.forbidden.value.is_empty() {
        return None;
    }
    if rule.params.skip_tests && edge.is_in_test_code(graph, policies) {
        return None;
    }
    matching_forbidden_finding(rule_id, &rule, from, to, edge)
}

fn matching_forbidden_finding(
    rule_id: &str,
    rule: &ResolvedRule,
    from: &GraphPackage,
    to: &GraphPackage,
    edge: &crate::graph::ResolvedEdge,
) -> Option<Finding> {
    let forbidden = &rule.params.forbidden;
    let from_names = PackageNames::new(&forbidden.directory, from);
    let to_names = PackageNames::new(&forbidden.directory, to);
    for pair in &forbidden.value {
        let (from_glob, Some(to_glob)) = (&pair.from, &pair.to) else {
            continue;
        };
        if subject_matches_glob(from_glob, &from_names) && subject_matches_glob(to_glob, &to_names)
        {
            return Some(finding(
                rule_id,
                rule.severity,
                format!(
                    "package {} is forbidden from depending on package {} ({} -> {})",
                    from.name, to.name, from_glob, to_glob
                ),
                Some(edge.from_file.clone()),
                Some(edge.line),
                Some(from.name.clone()),
                None,
            ));
        }
    }
    None
}

fn forbidden_library_finding(
    rule_id: &str,
    graph: &ArchGraph,
    policies: &PolicyIndex,
    item: &UnresolvedDependency,
    globs: &mut LibraryGlobs,
) -> Option<Finding> {
    let from = graph.packages.get(item.from_package.as_ref()?)?;
    let rule = import_rule(policies, from, &item.from_file, rule_id)?;
    let target = library_target(item);
    let forbidden = &rule.params.forbidden;
    let from_names = PackageNames::new(&forbidden.directory, from);
    let library = forbidden.value.iter().find_map(|pair| {
        let library = pair.external.as_ref()?;
        let glob = globs.get(library, &from.language)?;
        let matches = names_library(glob, target, &from.language)
            && subject_matches_glob(&pair.from, &from_names);
        matches.then_some(library)
    })?;
    if rule.params.skip_tests && item.is_in_test_code(graph, policies) {
        return None;
    }
    Some(finding(
        rule_id,
        rule.severity,
        format!(
            "package {} is forbidden from depending on {target} (external {library})",
            from.name
        ),
        Some(item.from_file.clone()),
        Some(item.line),
        Some(from.name.clone()),
        None,
    ))
}

fn library_target(item: &UnresolvedDependency) -> &str {
    let target = &item.target;
    target.strip_prefix("extern crate ").unwrap_or(target)
}

/// The `external` patterns, each compiled once. A project has far more imports
/// than patterns, and compiling a glob costs far more than matching it.
#[derive(Default)]
struct LibraryGlobs(HashMap<(String, LanguageId), Option<GlobMatcher>>);

impl LibraryGlobs {
    fn get(&mut self, pattern: &str, language: &LanguageId) -> Option<&GlobMatcher> {
        let key = (pattern.to_string(), language.clone());
        let compile = || {
            let glob = Glob::new(&library_name(pattern, language)).ok()?;
            Some(glob.compile_matcher())
        };
        self.0.entry(key).or_insert_with(compile).as_ref()
    }
}

/// Whether `glob` names `target` or something that contains it, so
/// `org.springframework` covers `org.springframework.web.Controller`.
fn names_library(glob: &GlobMatcher, target: &str, language: &LanguageId) -> bool {
    let target = library_name(target, language);
    // `lodash.merge` is an npm package of its own, not a part of `lodash`.
    let separators: &[char] = match language.as_str() {
        "typescript" | "javascript" => &['/'],
        _ => &['.', '/', ':'],
    };
    let mut prefixes = target
        .match_indices(separators)
        .map(|(end, _)| &target[..end]);
    glob.is_match(&target) || prefixes.any(|prefix| glob.is_match(prefix))
}

/// One spelling for names that a language lets people write in two ways.
fn library_name(name: &str, language: &LanguageId) -> String {
    match language.as_str() {
        // `async-trait` in Cargo.toml is `async_trait` in code.
        "rust" => name.replace('-', "_"),
        "typescript" | "javascript" => name.strip_prefix("node:").unwrap_or(name).to_string(),
        _ => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::LibraryGlobs;
    use archmonitor_plugin_api::LanguageId;

    fn names_library(pattern: &str, target: &str, language: &LanguageId) -> bool {
        let mut globs = LibraryGlobs::default();
        super::names_library(globs.get(pattern, language).unwrap(), target, language)
    }

    #[test]
    fn library_patterns_stop_at_name_boundaries() {
        let (java, typescript) = (LanguageId::java(), LanguageId::typescript());
        for (pattern, target, language) in [
            ("org.springframework", "org.springframework.web.X", &java),
            ("org.*.web", "org.springframework.web.X", &java),
            ("@angular/*", "@angular/core/testing", &typescript),
            ("tokio", "tokio::sync::Mutex", &LanguageId::rust()),
            ("boost", "boost/asio.hpp", &LanguageId::cpp()),
            ("react", "react", &typescript),
        ] {
            assert!(names_library(pattern, target, language), "{pattern}");
        }
        assert!(!names_library("react", "react-dom", &typescript));
        assert!(!names_library("lodash", "lodash.merge", &typescript));
        assert!(!names_library("org.spring", "org.springframework.X", &java));
    }

    #[test]
    fn both_spellings_of_a_library_match() {
        let (rust, javascript) = (LanguageId::rust(), LanguageId::javascript());
        for pattern in ["async-trait", "async_trait"] {
            assert!(names_library(pattern, "async_trait::async_trait", &rust));
        }
        for pattern in ["fs", "node:fs"] {
            for target in ["fs", "node:fs", "node:fs/promises"] {
                assert!(names_library(pattern, target, &javascript), "{pattern}");
            }
        }
        assert!(!names_library("fs", "fs-extra", &javascript));
    }
}

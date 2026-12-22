use super::support::{edge_is_resolved, finding, package_rule, subject_matches_glob};
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;
use archmonitor_plugin_api::{LanguageId, UnresolvedDependency};
use globset::Glob;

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
        findings.extend(
            graph
                .unresolved
                .iter()
                .filter_map(|item| forbidden_library_finding(self.id(), graph, policies, item)),
        );
        findings
    }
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
    let rule = package_rule(policies, from, rule_id)?;
    if rule.params.forbidden.is_empty() {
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
    for pair in &rule.params.forbidden {
        let (from_glob, Some(to_glob)) = (&pair.from, &pair.to) else {
            continue;
        };
        if subject_matches_glob(from_glob, from) && subject_matches_glob(to_glob, to) {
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
) -> Option<Finding> {
    let from = graph.packages.get(item.from_package.as_ref()?)?;
    let rule = package_rule(policies, from, rule_id)?;
    let target = item
        .target
        .strip_prefix("extern crate ")
        .unwrap_or(&item.target);
    let library = rule.params.forbidden.iter().find_map(|pair| {
        let library = pair.external.as_ref()?;
        let matches = subject_matches_glob(&pair.from, from)
            && names_library(library, target, &from.language);
        matches.then_some(library)
    })?;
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

/// Whether `pattern` names `target` or something that contains it, so
/// `org.springframework` covers `org.springframework.web.Controller`.
fn names_library(pattern: &str, target: &str, language: &LanguageId) -> bool {
    let pattern = library_name(pattern, language);
    let target = library_name(target, language);
    let Ok(glob) = Glob::new(&pattern) else {
        return false;
    };
    let glob = glob.compile_matcher();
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
    use super::names_library;
    use archmonitor_plugin_api::LanguageId;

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

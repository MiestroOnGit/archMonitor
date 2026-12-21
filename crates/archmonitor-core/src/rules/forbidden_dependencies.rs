use super::support::{edge_is_resolved, finding, package_rule, subject_matches_glob};
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::Finding;
use archmonitor_plugin_api::UnresolvedDependency;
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
        let matches = subject_matches_glob(&pair.from, from) && names_library(library, target);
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
fn names_library(pattern: &str, target: &str) -> bool {
    let Ok(glob) = Glob::new(pattern) else {
        return false;
    };
    let glob = glob.compile_matcher();
    let mut prefixes = target
        .match_indices(['.', '/', ':'])
        .map(|(end, _)| &target[..end]);
    glob.is_match(target) || prefixes.any(|prefix| glob.is_match(prefix))
}

#[cfg(test)]
mod tests {
    use super::names_library;

    #[test]
    fn library_patterns_stop_at_name_boundaries() {
        for (pattern, target) in [
            ("org.springframework", "org.springframework.web.Controller"),
            ("org.*.web", "org.springframework.web.Controller"),
            ("@angular/*", "@angular/core/testing"),
            ("tokio", "tokio::sync::Mutex"),
            ("boost", "boost/asio.hpp"),
            ("react", "react"),
        ] {
            assert!(names_library(pattern, target), "{pattern} {target}");
        }
        assert!(!names_library("react", "react-dom"));
        assert!(!names_library("org.spring", "org.springframework.web.X"));
    }
}

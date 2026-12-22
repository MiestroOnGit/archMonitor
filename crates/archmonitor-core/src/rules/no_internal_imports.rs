use super::support::{
    edge_is_resolved, file_lives_directly_in_package, file_name_is_entry, finding,
    header_in_include_or_root, internal_names_for, name_matches_internal, package_policy,
    package_rule, path_has_internal_name, public_entries_for,
};
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedPolicy};
use crate::report::Finding;
use archmonitor_plugin_api::{slash_path, LanguageId};

const GO_INTERNAL: &str = "internal";

pub struct NoInternalImports;

impl Rule for NoInternalImports {
    fn id(&self) -> &'static str {
        "no_internal_imports"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut findings = Vec::new();
        for edge in &graph.edges {
            if graph.is_same_package(&edge.from_package, &edge.to_package) {
                continue;
            }
            if !edge_is_resolved(graph, &edge.to_package) {
                continue;
            }
            let Some(from) = graph.packages.get(&edge.from_package) else {
                continue;
            };
            let Some(target) = graph.packages.get(&edge.to_package) else {
                continue;
            };
            if edge.is_rust_mod_declaration(from) {
                continue;
            }
            let Some(rule) = package_rule(policies, from, self.id()) else {
                continue;
            };
            if super::support::path_excluded(&edge.from_file, &rule.params.exclude) {
                continue;
            }
            let target_policy = package_policy(policies, target);
            if import_targets_internal(graph, from, target, edge, &target_policy) {
                findings.push(finding(
                    self.id(),
                    rule.severity,
                    format!(
                        "package {} imports internal unit of package {} ({})",
                        from.name, target.name, edge.raw_target
                    ),
                    Some(edge.from_file.clone()),
                    Some(edge.line),
                    Some(from.name.clone()),
                    None,
                ));
            }
        }
        findings
    }
}

fn import_targets_internal(
    graph: &ArchGraph,
    from: &GraphPackage,
    target: &GraphPackage,
    edge: &ResolvedEdge,
    policy: &ResolvedPolicy,
) -> bool {
    // `package store_test` lies in the directory of `store` and tests it.
    if target.language == LanguageId::go() && from.path == target.path {
        return false;
    }
    let mut internal_names = internal_names_for(policy);
    if shares_go_internal_parent(graph, from, target) {
        internal_names.retain(|name| name != GO_INTERNAL);
    }
    if name_matches_internal(&target.name, &internal_names)
        || path_has_internal_name(&target.path, &internal_names)
    {
        return true;
    }
    if let Some(file) = &edge.to_file {
        if path_has_internal_name(file, &internal_names) {
            return true;
        }
    }

    match target.language.as_str() {
        "java" | "csharp" => java_target_is_internal(target, edge),
        "c" | "cpp" => c_family_target_is_internal(target, edge),
        "typescript" | "javascript" | "python" | "rust" => {
            named_entry_target_is_internal(target, edge, policy)
        }
        _ => named_or_fully_public(target, edge, policy),
    }
}

/// Go opens `x/internal/…` to everything below `x`, and only to that. It compares
/// import paths, which differ from directories when a project has several modules.
fn shares_go_internal_parent(
    graph: &ArchGraph,
    from: &GraphPackage,
    target: &GraphPackage,
) -> bool {
    if target.language != LanguageId::go() {
        return false;
    }
    let path = |package: &GraphPackage| match graph.import_paths.get(&package.id) {
        Some(path) => path.clone(),
        None => slash_path(&package.path),
    };
    let (from, target) = (path(from), path(target));
    let target: Vec<&str> = target.split('/').collect();
    let internal = target.iter().rposition(|part| *part == GO_INTERNAL);
    internal.is_some_and(|index| {
        from.split('/')
            .take(index)
            .eq(target[..index].iter().copied())
    })
}

fn java_target_is_internal(target: &GraphPackage, edge: &ResolvedEdge) -> bool {
    match &edge.to_file {
        Some(file) => !file_lives_directly_in_package(target, file),
        None => false,
    }
}

fn c_family_target_is_internal(target: &GraphPackage, edge: &ResolvedEdge) -> bool {
    match &edge.to_file {
        Some(file) => !header_in_include_or_root(target, file),
        None => false,
    }
}

fn named_entry_target_is_internal(
    target: &GraphPackage,
    edge: &ResolvedEdge,
    policy: &ResolvedPolicy,
) -> bool {
    let entries = public_entries_for(&target.language, policy);
    if entries.is_empty() {
        return false;
    }
    if !package_has_entry_file(target, &entries) {
        // A package with no declared or default entry point is fully public.
        return false;
    }
    match &edge.to_file {
        Some(file) => !file_name_is_entry(file, &entries),
        None => false,
    }
}

fn named_or_fully_public(
    target: &GraphPackage,
    edge: &ResolvedEdge,
    policy: &ResolvedPolicy,
) -> bool {
    let entries = public_entries_for(&target.language, policy);
    if entries.is_empty() {
        return false;
    }
    named_entry_target_is_internal(target, edge, policy)
}

fn package_has_entry_file(package: &GraphPackage, entries: &[String]) -> bool {
    if file_name_is_entry(&package.path, entries) {
        return true;
    }
    package
        .files
        .iter()
        .any(|file| file_name_is_entry(file, entries))
}

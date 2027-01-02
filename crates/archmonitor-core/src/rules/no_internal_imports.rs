mod npm;
mod python;
pub(super) mod rust;
pub(super) use npm::{NoRelativePackageImports, NoUndeclaredDependencies};
pub(super) use python::NoPrivatePythonImports;

mod kotlin;
use super::support::{
    edge_is_resolved, file_name_is_entry, finding, header_in_include_or_root, import_rule,
    internal_names_for, name_matches_internal, package_policy, path_has_internal_name,
    public_entries_for,
};
use super::Rule;
use crate::graph::{ArchGraph, GraphPackage, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedPolicy, RuleParams};
use crate::report::Finding;
use archmonitor_plugin_api::UnresolvedDependency;
use archmonitor_plugin_api::{slash_path, LanguageId};
use std::collections::HashMap;
use std::path::Path;

const GO_INTERNAL: &str = "internal";

pub struct NoInternalImports;

impl Rule for NoInternalImports {
    fn id(&self) -> &'static str {
        "no_internal_imports"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let access: HashMap<_, _> = graph
            .import_access
            .iter()
            .map(|entry| ((&entry.from_file, entry.line, &entry.target), entry.public))
            .collect();
        let mut findings: Vec<_> = graph
            .unresolved
            .iter()
            .filter(|item| access.get(&(&item.from_file, item.line, &item.target)) == Some(&false))
            .filter_map(|item| blocked_export(graph, policies, item))
            .collect();
        let mut findings = Vec::new();
        let mut reported = kotlin::Reported::new();
        // A fully qualified signature is already an import at this location.
        let mut leaks = std::collections::BTreeSet::new();
        for (target, item) in &graph.signatures {
            if let Some(finding) = rust::signature(graph, policies, target, item) {
                leaks.insert((target, &item.file, item.line));
                findings.push(finding);
            }
        }
        for edge in &graph.edges {
            if leaks.contains(&(&edge.to_package, &edge.from_file, edge.line)) {
                continue;
            }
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
            let Some(rule) = import_rule(policies, from, &edge.from_file, self.id()) else {
                continue;
            };
            if let Some(name) = kotlin::imported(graph, target, &edge.raw_target, &rule) {
                reported.insert((edge.from_file.as_path(), name.qualified_name.as_str()));
                findings.push(kotlin::report(&rule, name, &edge.from_file, edge.line));
                continue;
            }
            let target_policy = package_policy(policies, target);
            let published = access.get(&(&edge.from_file, edge.line, &edge.raw_target));
            let hidden = declared_api(graph, from, target, edge, &target_policy)
                .or_else(|| published.map(|v| !*v))
                .unwrap_or_else(|| {
                    import_targets_internal(graph, from, target, edge, &target_policy, &rule.params)
                });
            if hidden {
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
        findings.extend(
            graph
                .crate_items
                .iter()
                .filter_map(|item| rust::restricted(graph, policies, item)),
        );
        findings.extend(kotlin::type_uses(graph, policies, reported));
        findings
    }
}

fn blocked_export(
    graph: &ArchGraph,
    policies: &PolicyIndex,
    item: &UnresolvedDependency,
) -> Option<Finding> {
    let from = graph.packages.get(item.from_package.as_ref()?)?;
    let id = NoInternalImports.id();
    let rule = import_rule(policies, from, &item.from_file, id)?;
    Some(finding(
        id,
        rule.severity,
        format!(
            "package {} imports {} outside the declared exports",
            from.name, item.target
        ),
        Some(item.from_file.clone()),
        Some(item.line),
        Some(from.name.clone()),
        None,
    ))
}

fn import_targets_internal(
    graph: &ArchGraph,
    from: &GraphPackage,
    target: &GraphPackage,
    edge: &ResolvedEdge,
    policy: &ResolvedPolicy,
    params: &RuleParams,
) -> bool {
    // `package store_test` lies in the directory of `store` and tests it.
    if target.language == LanguageId::go() && from.path == target.path {
        return false;
    }
    let mut internal_names = internal_names_for(&target.language, policy);
    if shares_go_internal_parent(graph, from, target) {
        internal_names.retain(|name| name != GO_INTERNAL);
    }
    let place = place_of_importer(from, target, &internal_names);
    let is_open = match place {
        Some(Place::Parent) => params.allow_parent,
        Some(Place::Within) => params.allow_within,
        None => false,
    };
    if is_open {
        // An `impl.ts` in `api/internal` is internal to that package. A Rust file is
        // the package itself.
        let stem = edge.to_file.as_deref().and_then(Path::file_stem);
        let stem = stem.filter(|_| target.language != LanguageId::rust());
        if stem.is_some_and(|stem| path_has_internal_name(Path::new(stem), &internal_names)) {
            return true;
        }
        // The parent may use every file, whatever the entry file.
        if place == Some(Place::Parent) {
            return false;
        }
    } else if name_matches_internal(&target.name, &internal_names)
        || path_has_internal_name(&target.path, &internal_names)
        || edge
            .to_file
            .as_deref()
            .is_some_and(|file| path_has_internal_name(file, &internal_names))
    {
        return true;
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

/// Where an importer stands to an internal package.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    /// `api` holds `api.internal`.
    Parent,
    /// `api.internal.store` lies in `api.internal`, as that package itself does.
    Within,
}

/// The place of `from` to the innermost internal package that `target` is or lies
/// in. The names decide. The paths do when only a directory is internal.
fn place_of_importer(
    from: &GraphPackage,
    target: &GraphPackage,
    internal_names: &[String],
) -> Option<Place> {
    let is_internal = |part: &&str| name_matches_internal(part, internal_names);
    let names = [&*from.name, &*target.name];
    let paths = [slash_path(&from.path), slash_path(&target.path)];
    let paths = [paths[0].trim_start_matches('.'), &paths[1]];
    let [from, target] = [
        names.map(|name| parts(name, &['.', '/', ':'])),
        paths.map(|path| parts(path, &['/'])),
    ]
    .into_iter()
    .find(|[_, target]| target.iter().any(is_internal))?;
    let internal = target.iter().rposition(is_internal)?;
    if from == target[..internal] {
        Some(Place::Parent)
    } else if from.starts_with(&target[..=internal]) {
        Some(Place::Within)
    } else {
        None
    }
}

fn parts<'a>(text: &'a str, separators: &[char]) -> Vec<&'a str> {
    let parts = text.split(separators);
    parts.filter(|part| !part.is_empty()).collect()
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

/// A type is internal in a directory below that of its package. A package can lie
/// in several places, such as two modules, so any directory above that holds
/// files of the package makes the difference, not one path.
fn java_target_is_internal(target: &GraphPackage, edge: &ResolvedEdge) -> bool {
    let Some(directory) = edge.to_file.as_deref().and_then(Path::parent) else {
        return false;
    };
    let mut above = directory.ancestors().skip(1);
    above.any(|above| target.files.iter().any(|file| file.parent() == Some(above)))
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

fn declared_api(
    graph: &ArchGraph,
    from: &GraphPackage,
    target: &GraphPackage,
    edge: &ResolvedEdge,
    policy: &ResolvedPolicy,
) -> Option<bool> {
    use crate::scope::{relative_to, PackageNames};
    let modules = &policy.encapsulation.modules;
    if modules.value.is_empty() {
        return None;
    }
    let matches = |package: &GraphPackage, root: &str, children: bool| {
        let names = PackageNames::new(&modules.directory, package);
        let import = graph.import_paths.get(&package.id).map(String::as_str);
        let candidates = [names.name.as_ref(), names.id.as_ref(), &names.path];
        let mut all = candidates.into_iter().chain(import);
        all.any(|name| {
            name.strip_prefix(root).is_some_and(|s| {
                s.is_empty() || children && (s.starts_with("::") || s.starts_with(['.', '/']))
            })
        })
    };
    let module = modules
        .value
        .iter()
        .filter(|m| matches(target, &m.root, true))
        .max_by_key(|m| m.root.len())?;
    if matches(from, &module.root, true) {
        return Some(false);
    }
    let published = module.packages.iter().any(|p| matches(target, p, false));
    let file = edge
        .to_file
        .as_deref()
        .map(|f| slash_path(&relative_to(&modules.directory, f)));
    let entry = file.is_some_and(|f| module.files.contains(&f));
    Some(!published && !entry)
}

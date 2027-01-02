use crate::collect::injections::PLAIN_TYPES;
use crate::contracts::resolve_contracts;
use crate::modules::ModuleIndex;
use crate::packages::{build_directory_packages, package_id_for_file};
use crate::pending::{ImportedName, Pending, PendingImport};
use archmonitor_plugin_api::{
    slash_path, EdgeFact, ExtractContext, LanguageFacts, LanguageId, SourceFile, SourceLinks,
    UnresolvedDependency,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &mut Pending,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    facts.packages = build_directory_packages(LanguageId::python(), files);
    resolve_imports(cx, files, pending, facts, links);
    if let Some(links) = links {
        register_aliases(pending, facts, files, links);
    }
    resolve_contracts(pending, facts, links);
    pending
        .data_types
        .drop_indexed(&PLAIN_TYPES, facts, links, &pending.injection_sites);
    for injection in &mut facts.injections {
        for label in &mut injection.collaborators {
            label.retain(|ch| ch != '\0');
        }
    }
}

fn resolve_imports(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let index = ModuleIndex::build(cx, files);
    let mut seen_edges: HashSet<(String, String, u32, String)> = HashSet::new();
    for import in &pending.imports {
        record_import(&index, import, pending, facts, &mut seen_edges, links);
    }
}

fn record_import(
    index: &ModuleIndex,
    import: &PendingImport,
    pending: &Pending,
    facts: &mut LanguageFacts,
    seen_edges: &mut HashSet<(String, String, u32, String)>,
    links: Option<&dyn SourceLinks>,
) {
    let resolved = index.resolve(import, links);
    if resolved.is_empty() {
        if import.runtime.is_some() {
            return;
        }
        facts.unresolved.push(UnresolvedDependency {
            from_package: Some(import.from_package.clone()),
            from_file: import.from_file.clone(),
            line: import.line,
            target: import_target_label(import),
            external: index.is_external(import),
            in_test: false,
        });
        return;
    }
    if let [target] = resolved.as_slice() {
        crate::exports::check_import(pending, import, target, facts);
    }
    for target in resolved {
        push_import_edge(import, target, facts, seen_edges);
    }
}

fn push_import_edge(
    import: &PendingImport,
    target: &Path,
    facts: &mut LanguageFacts,
    seen_edges: &mut HashSet<(String, String, u32, String)>,
) {
    if target == import.from_file {
        return;
    }
    let key = (
        slash_path(&import.from_file),
        slash_path(target),
        import.line,
        import_target_label(import),
    );
    if !seen_edges.insert(key) {
        return;
    }
    facts.edges.push(EdgeFact {
        from_package: import.from_package.clone(),
        from_file: import.from_file.clone(),
        to_package: package_id_for_file(target),
        to_file: Some(target.to_path_buf()),
        line: import.line,
        raw_target: import_target_label(import),
        in_test: false,
        type_only: import.type_only,
    });
}

fn import_target_label(import: &PendingImport) -> String {
    if import.relative_level > 0 {
        format!("{}{}", ".".repeat(import.relative_level), import.module)
    } else {
        import.module.clone()
    }
}

fn register_aliases(
    pending: &mut Pending,
    facts: &LanguageFacts,
    files: &[SourceFile],
    links: &dyn SourceLinks,
) {
    if pending.type_aliases.is_empty() {
        return;
    }
    let mut classes: HashMap<_, _> = pending
        .declarations
        .iter()
        .map(|(site, id)| (site.clone(), id))
        .collect();
    extract_common::DataTypes::include_aliases(&mut classes, &pending.type_aliases, links);

    for (alias, _) in &pending.type_aliases {
        if let Some(&id) = classes.get(alias) {
            pending.alias_classes.push((alias.clone(), id.clone()));
        }
    }
    mark_aliases(pending, facts, files, links);
    if !pending.injection_sites.is_empty() {
        pending
            .data_types
            .link_aliases(&pending.type_aliases, links);
    }
}

type Name<'a> = (&'a Path, &'a str);

/// Record the need for a link even if an alias occurrence is missing. These
/// names can require evidence but never supply the type on their own.
fn mark_aliases(
    pending: &mut Pending,
    facts: &LanguageFacts,
    files: &[SourceFile],
    links: &dyn SourceLinks,
) {
    let sources: HashMap<_, _> = files
        .iter()
        .map(|f| (&f.relative_path, &f.contents))
        .collect();
    let mut dependents = import_bindings(&pending.from_imports, facts);
    let mut assignments = HashMap::new();
    for (alias, rhs) in &pending.type_aliases {
        let source = sources[&alias.file];
        let name = (alias.file.as_path(), &source[alias.bytes.clone()]);
        assignments.insert(name, (alias, rhs));
        if !source[..rhs.bytes.start].trim_end().ends_with('.') {
            let token = &source[rhs.bytes.clone()];
            dependents
                .entry((&alias.file, token))
                .or_default()
                .push(name);
        }
    }
    let mut roots: Vec<_> = facts
        .types
        .iter()
        .filter(|ty| !ty.is_nested)
        .map(|ty| ((ty.file.as_path(), ty.name.as_str()), false))
        .collect();
    for (alias, _) in &pending.alias_classes {
        let name = &sources[&alias.file][alias.bytes.clone()];
        roots.push(((alias.file.as_path(), name), true));
    }
    while let Some((name, inherited)) = roots.pop() {
        let assignment = assignments.get(&name);
        let needs_proof = inherited || assignment.is_some();
        if needs_proof {
            pending.data_types.note_alias(name.0, name.1);
        }
        if let Some((alias, rhs)) = assignments.remove(&name) {
            links.local_alias(alias, rhs);
        }
        for &next in dependents.remove(&name).iter().flatten() {
            roots.push((next, needs_proof));
        }
    }
}

/// A route through a package is usable only when the import unambiguously
/// leads to the named module itself.
fn import_bindings<'a>(
    imports_by_file: &'a HashMap<PathBuf, Vec<ImportedName>>,
    facts: &'a LanguageFacts,
) -> HashMap<Name<'a>, Vec<Name<'a>>> {
    let mut routes = HashMap::new();
    for edge in &facts.edges {
        let key = (&edge.from_file, edge.line, edge.raw_target.as_str());
        routes
            .entry(key)
            .and_modify(|file| *file = None)
            .or_insert(edge.to_file.as_deref());
    }
    let mut found = HashMap::<Name, Vec<Name>>::new();
    for (file, imports) in imports_by_file {
        for item in imports {
            let key = (file, item.line, item.module.as_str());
            let Some(&Some(target)) = routes.get(&key) else {
                continue;
            };
            if crate::modules::module_matches(item.module.trim_start_matches('.'), target) {
                found
                    .entry((target, &item.original))
                    .or_default()
                    .push((file, &item.binding));
            }
        }
    }
    found
}

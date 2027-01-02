mod impls;
mod signatures;

use self::impls::resolve_impls;
use crate::index::ModuleIndex;
use crate::inject::PLAIN_TYPES;
use crate::lookup::lookup_named_type;
use crate::paths::raw_use_target;
use crate::pending::{Collected, Parameter};
use crate::uses::{crate_root_for_name, resolve_use, IndexedUses, ResolvedTarget};
use archmonitor_plugin_api::{
    slash_path, EdgeFact, InjectionFact, InjectionSite, LanguageFacts, LanguageId, LinkUse,
    PackageId, SourceLinks, UnresolvedDependency,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub fn resolve_facts(
    index: &ModuleIndex,
    collected: &Collected,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    facts.packages = index.package_facts();
    facts.types = collected.types.clone();
    resolve_injections(index, collected, facts, links);
    let mut edges = Vec::new();
    let mut unresolved = Vec::new();
    let mut seen_edges = BTreeSet::new();
    resolve_mod_edges(index, &mut edges, &mut unresolved, &mut seen_edges);
    resolve_use_edges(
        index,
        links,
        collected,
        &mut edges,
        &mut unresolved,
        &mut seen_edges,
    );
    resolve_extern_edges(
        index,
        collected,
        &mut edges,
        &mut unresolved,
        &mut seen_edges,
    );
    signatures::resolve(index, collected, facts, links);
    crate::collect::visibility::resolve(index, collected, facts);
    resolve_impls(index, collected, facts, links);
    facts.edges = edges;
    facts.unresolved = unresolved;
    sort_facts(facts);
}

fn resolve_injections(
    index: &ModuleIndex,
    collected: &Collected,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let is_data = collected
        .data_types
        .filter(&PLAIN_TYPES, &facts.types, links);
    for pending in &collected.injections {
        let linked_type = || {
            collected
                .definition(
                    links,
                    pending.type_site.as_ref(),
                    LinkUse::Injection,
                    Some(&pending.type_name),
                )
                .filter(|ty| ty.is_concrete)
        };
        let Some(type_id) = lookup_named_type(index, &facts.types, pending, linked_type) else {
            continue;
        };
        let collaborators: Vec<_> = pending
            .parameters
            .iter()
            .filter(|item| !is_plain(item, links) && !is_data(&item.spelling, item.site.as_ref()))
            .map(|item| item.label.clone())
            .collect();
        facts.injections.push(InjectionFact {
            type_id,
            site: InjectionSite::Constructor,
            collaborator_count: collaborators.len() as u32,
            collaborators,
            file: pending.file.clone(),
            line: pending.line,
        });
    }
}

fn is_plain(item: &Parameter, links: Option<&dyn SourceLinks>) -> bool {
    item.plain
        && !item
            .site
            .as_ref()
            .zip(links)
            .is_some_and(|(site, links)| PLAIN_TYPES.has_project_type(&item.spelling, site, links))
}

fn resolve_mod_edges(
    index: &ModuleIndex,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    for edge in &index.mod_edges {
        record_mod_edge(index, edge, edges, unresolved, seen_edges);
    }
}

fn record_mod_edge(
    index: &ModuleIndex,
    edge: &crate::index::ModEdge,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    if let Some(child_file) = &edge.child_file {
        // Multiple include! loads can share a module and line.
        if edge.raw_target.starts_with("include!") {
            edges.push(EdgeFact {
                from_package: ModuleIndex::package_id(&edge.from_module),
                from_file: edge.from_file.clone(),
                to_package: ModuleIndex::package_id(&edge.child_module),
                to_file: Some(child_file.clone()),
                line: edge.line,
                raw_target: edge.raw_target.clone(),
                in_test: is_test_mod(index, edge),
                type_only: false,
            });
            return;
        }
        push_edge(
            edges,
            seen_edges,
            EdgeDraft {
                from_module: &edge.from_module,
                from_file: &edge.from_file,
                to_module: &edge.child_module,
                to_file: Some(child_file.clone()),
                line: edge.line,
                raw_target: edge.raw_target.clone(),
                in_test: is_test_mod(index, edge),
            },
        );
        return;
    }
    if index.modules.contains_key(&edge.child_module) {
        unresolved.push(missing_mod_dep(index, edge));
    }
}

fn is_test_mod(index: &ModuleIndex, edge: &crate::index::ModEdge) -> bool {
    edge.gated || index.is_test_file(&edge.from_file)
}

fn missing_mod_dep(index: &ModuleIndex, edge: &crate::index::ModEdge) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(PackageId::new(&LanguageId::rust(), &edge.from_module)),
        from_file: edge.from_file.clone(),
        line: edge.line,
        target: edge.raw_target.clone(),
        external: false,
        in_test: is_test_mod(index, edge),
    }
}

fn resolve_use_edges(
    index: &ModuleIndex,
    links: Option<&dyn SourceLinks>,
    collected: &Collected,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    let context = links.map(|links| IndexedUses::new(index, collected, links));
    for pending in &collected.uses {
        let source = resolve_use(index, pending);
        let target = match (&source, &context) {
            (ResolvedTarget::External, Some(uses)) => uses.target(pending).unwrap_or(source),
            _ => source,
        };
        record_use_edge(target, pending, edges, unresolved, seen_edges);
    }
}

fn record_use_edge(
    target: ResolvedTarget,
    pending: &crate::pending::PendingUse,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    match target {
        ResolvedTarget::Package { module, file } => {
            push_use_package_edge(pending, &module, file, edges, seen_edges);
        }
        ResolvedTarget::External => unresolved.push(use_dep(pending, true)),
        ResolvedTarget::Missing => unresolved.push(use_dep(pending, false)),
    }
}

fn push_use_package_edge(
    pending: &crate::pending::PendingUse,
    module: &str,
    file: Option<PathBuf>,
    edges: &mut Vec<EdgeFact>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    if module == pending.from_module {
        return;
    }
    push_edge(
        edges,
        seen_edges,
        EdgeDraft {
            from_module: &pending.from_module,
            from_file: &pending.from_file,
            to_module: module,
            to_file: file,
            line: pending.line,
            raw_target: raw_use_target(&pending.item),
            in_test: pending.in_test,
        },
    );
}

fn use_dep(pending: &crate::pending::PendingUse, external: bool) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(ModuleIndex::package_id(&pending.from_module)),
        from_file: pending.from_file.clone(),
        line: pending.line,
        target: raw_use_target(&pending.item),
        external,
        in_test: pending.in_test,
    }
}

fn resolve_extern_edges(
    index: &ModuleIndex,
    collected: &Collected,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    for pending in &collected.externs {
        record_extern_edge(index, pending, edges, unresolved, seen_edges);
    }
}

fn record_extern_edge(
    index: &ModuleIndex,
    pending: &crate::pending::PendingExtern,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    if !index.crate_names.contains(&pending.name) {
        unresolved.push(extern_dep(pending));
        return;
    }
    push_known_extern_edge(index, pending, edges, seen_edges);
}

fn push_known_extern_edge(
    index: &ModuleIndex,
    pending: &crate::pending::PendingExtern,
    edges: &mut Vec<EdgeFact>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    let Some(root) = crate_root_for_name(index, &pending.name) else {
        return;
    };
    if root == pending.from_module {
        return;
    }
    push_edge(
        edges,
        seen_edges,
        EdgeDraft {
            from_module: &pending.from_module,
            from_file: &pending.from_file,
            to_module: &root,
            to_file: crate_root_file(index, &root),
            line: pending.line,
            raw_target: format!("extern crate {}", pending.name),
            in_test: pending.in_test,
        },
    );
}

fn crate_root_file(index: &ModuleIndex, root: &str) -> Option<PathBuf> {
    index
        .modules
        .get(root)
        .and_then(|module| module.files.iter().next().cloned())
}

fn extern_dep(pending: &crate::pending::PendingExtern) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(ModuleIndex::package_id(&pending.from_module)),
        from_file: pending.from_file.clone(),
        line: pending.line,
        target: format!("extern crate {}", pending.name),
        external: true,
        in_test: pending.in_test,
    }
}

fn sort_facts(facts: &mut LanguageFacts) {
    facts.packages.sort_by(|a, b| a.name.cmp(&b.name));
    facts.types.sort_by(|a, b| {
        a.qualified_name
            .cmp(&b.qualified_name)
            .then(a.line.cmp(&b.line))
    });
}

struct EdgeDraft<'a> {
    from_module: &'a str,
    from_file: &'a Path,
    to_module: &'a str,
    to_file: Option<PathBuf>,
    line: u32,
    raw_target: String,
    in_test: bool,
}

fn push_edge(
    edges: &mut Vec<EdgeFact>,
    seen: &mut BTreeSet<(String, String, String, u32)>,
    draft: EdgeDraft<'_>,
) {
    let key = (
        draft.from_module.to_string(),
        slash_path(draft.from_file),
        draft.to_module.to_string(),
        draft.line,
    );
    if !seen.insert(key) {
        return;
    }
    edges.push(EdgeFact {
        from_package: ModuleIndex::package_id(draft.from_module),
        from_file: draft.from_file.to_path_buf(),
        to_package: ModuleIndex::package_id(draft.to_module),
        to_file: draft.to_file,
        line: draft.line,
        raw_target: draft.raw_target,
        in_test: draft.in_test,
        type_only: false,
    });
}

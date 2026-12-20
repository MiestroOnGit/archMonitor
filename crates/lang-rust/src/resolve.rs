use crate::index::ModuleIndex;
use crate::lookup::{lookup_named_type, lookup_type};
use crate::paths::raw_use_target;
use crate::pending::Collected;
use crate::uses::{crate_root_for_name, resolve_use, ResolvedTarget};
use archmonitor_plugin_api::{
    slash_path, EdgeFact, ImplementationFact, InjectionFact, InjectionSite, LanguageFacts,
    LanguageId, PackageId, UnresolvedDependency,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub fn resolve_facts(index: &ModuleIndex, collected: &Collected, facts: &mut LanguageFacts) {
    facts.packages = index.package_facts();
    facts.types = collected.types.clone();
    facts.injections = resolve_injections(index, collected, &facts.types);
    let mut edges = Vec::new();
    let mut unresolved = Vec::new();
    let mut seen_edges = BTreeSet::new();
    resolve_mod_edges(index, &mut edges, &mut unresolved, &mut seen_edges);
    resolve_use_edges(
        index,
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
    facts.implementations = resolve_impls(index, collected, &facts.types);
    facts.edges = edges;
    facts.unresolved = unresolved;
    sort_facts(facts);
}

fn resolve_injections(
    index: &ModuleIndex,
    collected: &Collected,
    types: &[archmonitor_plugin_api::TypeFact],
) -> Vec<InjectionFact> {
    collected
        .injections
        .iter()
        .filter_map(|pending| {
            let type_id = lookup_named_type(
                index,
                types,
                &pending.from_module,
                &pending.file,
                &pending.type_name,
                &pending.type_path,
                &pending.aliases,
            )?;
            Some(InjectionFact {
                type_id,
                site: InjectionSite::Constructor,
                collaborator_count: pending.collaborators.len() as u32,
                collaborators: pending.collaborators.clone(),
                file: pending.file.clone(),
                line: pending.line,
            })
        })
        .collect()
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
            },
        );
        return;
    }
    if index.modules.contains_key(&edge.child_module) {
        unresolved.push(missing_mod_dep(edge));
    }
}

fn missing_mod_dep(edge: &crate::index::ModEdge) -> UnresolvedDependency {
    UnresolvedDependency {
        from_package: Some(PackageId::new(&LanguageId::rust(), &edge.from_module)),
        from_file: edge.from_file.clone(),
        line: edge.line,
        target: edge.raw_target.clone(),
        external: false,
    }
}

fn resolve_use_edges(
    index: &ModuleIndex,
    collected: &Collected,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    for pending in &collected.uses {
        record_use_edge(index, pending, edges, unresolved, seen_edges);
    }
}

fn record_use_edge(
    index: &ModuleIndex,
    pending: &crate::pending::PendingUse,
    edges: &mut Vec<EdgeFact>,
    unresolved: &mut Vec<UnresolvedDependency>,
    seen_edges: &mut BTreeSet<(String, String, String, u32)>,
) {
    match resolve_use(index, pending) {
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
    }
}

fn resolve_impls(
    index: &ModuleIndex,
    collected: &Collected,
    types: &[archmonitor_plugin_api::TypeFact],
) -> Vec<ImplementationFact> {
    let mut implementations = Vec::new();
    for pending in &collected.impls {
        if let Some(item) = resolved_impl(index, types, pending) {
            implementations.push(item);
        }
    }
    implementations
}

fn resolved_impl(
    index: &ModuleIndex,
    types: &[archmonitor_plugin_api::TypeFact],
    pending: &crate::pending::PendingImpl,
) -> Option<ImplementationFact> {
    let implementor = lookup_type(index, types, pending, &pending.type_path)?;
    let contract = lookup_type(index, types, pending, &pending.trait_path)?;
    Some(ImplementationFact {
        implementor: implementor.id.clone(),
        contract: contract.id.clone(),
        file: pending.from_file.clone(),
        line: pending.line,
    })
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
    });
}

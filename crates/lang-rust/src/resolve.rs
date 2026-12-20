use crate::collect::{Collected, PendingImpl, PendingUse};
use crate::modules::ModuleIndex;
use crate::paths::{join_module_path, raw_use_target, split_module_path, UseItem};
use archmonitor_plugin_api::{
    slash_path, EdgeFact, ImplementationFact, LanguageFacts, PackageId, TypeFact, TypeId,
    UnresolvedDependency,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
enum ResolvedTarget {
    Package {
        module: String,
        file: Option<PathBuf>,
    },
    External,
    Missing,
}

pub fn resolve_facts(index: &ModuleIndex, collected: &Collected, facts: &mut LanguageFacts) {
    facts.packages = index.package_facts();
    facts.types = collected.types.clone();
    facts.injections = collected
        .injections
        .iter()
        .filter_map(|pending| {
            let type_id = lookup_named_type(
                index,
                &facts.types,
                &pending.from_module,
                &pending.file,
                &pending.type_name,
                &pending.type_path,
                &pending.aliases,
            )?;
            Some(archmonitor_plugin_api::InjectionFact {
                type_id,
                site: archmonitor_plugin_api::InjectionSite::Constructor,
                collaborator_count: pending.collaborators.len() as u32,
                collaborators: pending.collaborators.clone(),
                file: pending.file.clone(),
                line: pending.line,
            })
        })
        .collect();

    let mut edges = Vec::new();
    let mut unresolved = Vec::new();
    let mut seen_edges = BTreeSet::new();

    for edge in &index.mod_edges {
        if let Some(child_file) = &edge.child_file {
            push_edge(
                &mut edges,
                &mut seen_edges,
                EdgeDraft {
                    from_module: &edge.from_module,
                    from_file: &edge.from_file,
                    to_module: &edge.child_module,
                    to_file: Some(child_file.clone()),
                    line: edge.line,
                    raw_target: edge.raw_target.clone(),
                },
            );
        } else if index.modules.contains_key(&edge.child_module) {
            unresolved.push(UnresolvedDependency {
                from_package: Some(PackageId::new(
                    &archmonitor_plugin_api::LanguageId::rust(),
                    &edge.from_module,
                )),
                from_file: edge.from_file.clone(),
                line: edge.line,
                target: edge.raw_target.clone(),
                external: false,
            });
        }
    }

    for pending in &collected.uses {
        match resolve_use(index, pending) {
            ResolvedTarget::Package { module, file } => {
                if module != pending.from_module {
                    push_edge(
                        &mut edges,
                        &mut seen_edges,
                        EdgeDraft {
                            from_module: &pending.from_module,
                            from_file: &pending.from_file,
                            to_module: &module,
                            to_file: file,
                            line: pending.line,
                            raw_target: raw_use_target(&pending.item),
                        },
                    );
                }
            }
            ResolvedTarget::External => unresolved.push(UnresolvedDependency {
                from_package: Some(ModuleIndex::package_id(&pending.from_module)),
                from_file: pending.from_file.clone(),
                line: pending.line,
                target: raw_use_target(&pending.item),
                external: true,
            }),
            ResolvedTarget::Missing => unresolved.push(UnresolvedDependency {
                from_package: Some(ModuleIndex::package_id(&pending.from_module)),
                from_file: pending.from_file.clone(),
                line: pending.line,
                target: raw_use_target(&pending.item),
                external: false,
            }),
        }
    }

    for pending in &collected.externs {
        if index.crate_names.contains(&pending.name) {
            if let Some(root) = crate_root_for_name(index, &pending.name) {
                if root != pending.from_module {
                    let file = index
                        .modules
                        .get(&root)
                        .and_then(|module| module.files.iter().next().cloned());
                    push_edge(
                        &mut edges,
                        &mut seen_edges,
                        EdgeDraft {
                            from_module: &pending.from_module,
                            from_file: &pending.from_file,
                            to_module: &root,
                            to_file: file,
                            line: pending.line,
                            raw_target: format!("extern crate {}", pending.name),
                        },
                    );
                }
            }
        } else {
            unresolved.push(UnresolvedDependency {
                from_package: Some(ModuleIndex::package_id(&pending.from_module)),
                from_file: pending.from_file.clone(),
                line: pending.line,
                target: format!("extern crate {}", pending.name),
                external: true,
            });
        }
    }

    let mut implementations = Vec::new();
    for pending in &collected.impls {
        if let (Some(implementor), Some(contract)) = (
            lookup_type(index, &facts.types, pending, &pending.type_path),
            lookup_type(index, &facts.types, pending, &pending.trait_path),
        ) {
            implementations.push(ImplementationFact {
                implementor: implementor.id.clone(),
                contract: contract.id.clone(),
                file: pending.from_file.clone(),
                line: pending.line,
            });
        }
    }

    facts.edges = edges;
    facts.implementations = implementations;
    facts.unresolved = unresolved;
    facts.packages.sort_by(|a, b| a.name.cmp(&b.name));
    facts.types.sort_by(|a, b| {
        a.qualified_name
            .cmp(&b.qualified_name)
            .then(a.line.cmp(&b.line))
    });
}

fn resolve_use(index: &ModuleIndex, pending: &PendingUse) -> ResolvedTarget {
    resolve_segments(index, &pending.from_module, &pending.item)
}

fn resolve_segments(index: &ModuleIndex, from_module: &str, item: &UseItem) -> ResolvedTarget {
    let Some(absolute) = absolutize(index, from_module, &item.segments) else {
        return ResolvedTarget::Missing;
    };
    if absolute.is_empty() {
        return ResolvedTarget::Missing;
    }
    let first = &absolute[0];
    if !crate_known(index, first) {
        return ResolvedTarget::External;
    }
    if let Some(module) = longest_module_prefix(index, &absolute) {
        let file = index
            .modules
            .get(&module)
            .and_then(|info| info.files.iter().next().cloned());
        ResolvedTarget::Package { module, file }
    } else {
        ResolvedTarget::Missing
    }
}

fn absolutize(index: &ModuleIndex, from_module: &str, segments: &[String]) -> Option<Vec<String>> {
    if segments.is_empty() {
        return None;
    }
    let mut current = split_module_path(from_module);
    let crate_root = current.first().cloned().unwrap_or_default();
    let mut idx = 0;
    match segments[0].as_str() {
        "crate" => {
            current = vec![crate_root];
            idx = 1;
        }
        "self" => {
            idx = 1;
        }
        "super" => {
            while idx < segments.len() && segments[idx] == "super" {
                if current.len() <= 1 {
                    return None;
                }
                current.pop();
                idx += 1;
            }
        }
        other => {
            let child = format!("{from_module}::{other}");
            if index.modules.contains_key(&child) {
                current.push(other.to_string());
                idx = 1;
            } else if crate_known(index, other) {
                let root = crate_root_for_name(index, other).unwrap_or_else(|| other.to_string());
                current = split_module_path(&root);
                idx = 1;
            } else {
                return Some(segments.to_vec());
            }
        }
    }
    current.extend(segments[idx..].iter().cloned());
    Some(current)
}

fn longest_module_prefix(index: &ModuleIndex, absolute: &[String]) -> Option<String> {
    for len in (1..=absolute.len()).rev() {
        let candidate = join_module_path(&absolute[..len]);
        if index.modules.contains_key(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn crate_known(index: &ModuleIndex, name: &str) -> bool {
    index.crate_names.contains(name)
        || index.modules.contains_key(name)
        || index.crate_roots.contains_key(name)
}

fn crate_root_for_name(index: &ModuleIndex, name: &str) -> Option<String> {
    if index.modules.contains_key(name) {
        return Some(name.to_string());
    }
    index
        .crate_roots
        .iter()
        .find(|(_, crate_name)| crate_name.as_str() == name)
        .map(|(root, _)| root.clone())
}

fn lookup_type<'a>(
    index: &ModuleIndex,
    types: &'a [TypeFact],
    pending: &PendingImpl,
    path: &[String],
) -> Option<&'a TypeFact> {
    lookup_type_fact(index, types, &pending.from_module, path, &pending.aliases)
}

fn lookup_named_type(
    index: &ModuleIndex,
    types: &[TypeFact],
    from_module: &str,
    file: &Path,
    type_name: &str,
    type_path: &[String],
    aliases: &[UseItem],
) -> Option<TypeId> {
    if let Some(found) = types.iter().find(|ty| {
        ty.file == file
            && ty.name == type_name
            && ty.package_id == ModuleIndex::package_id(from_module)
    }) {
        return Some(found.id.clone());
    }
    lookup_type_fact(index, types, from_module, type_path, aliases).map(|ty| ty.id.clone())
}

fn lookup_type_fact<'a>(
    index: &ModuleIndex,
    types: &'a [TypeFact],
    from_module: &str,
    path: &[String],
    aliases: &[UseItem],
) -> Option<&'a TypeFact> {
    if path.is_empty() {
        return None;
    }
    let item = UseItem {
        segments: expand_alias(path, aliases),
        alias: None,
        wildcard: false,
    };
    let absolute = absolutize(index, from_module, &item.segments)?;
    let type_name = absolute.last()?.clone();
    if absolute.len() > 1 {
        if let Some(module) = longest_module_prefix(index, &absolute[..absolute.len() - 1]) {
            if let Some(found) = types.iter().find(|ty| {
                ty.name == type_name
                    && ty.package_id == ModuleIndex::package_id(&module)
                    && !ty.is_nested
            }) {
                return Some(found);
            }
        }
    }
    if let Some(found) = types.iter().find(|ty| {
        ty.name == type_name
            && ty.package_id == ModuleIndex::package_id(from_module)
            && !ty.is_nested
    }) {
        return Some(found);
    }
    types
        .iter()
        .find(|ty| ty.name == type_name && !ty.is_nested)
}

fn expand_alias(path: &[String], aliases: &[UseItem]) -> Vec<String> {
    if path.len() == 1 {
        if let Some(alias) = aliases.iter().find(|item| {
            item.alias.as_deref() == Some(path[0].as_str())
                || (item.alias.is_none()
                    && item.segments.last().map(String::as_str) == Some(path[0].as_str()))
        }) {
            return alias.segments.clone();
        }
    }
    path.to_vec()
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

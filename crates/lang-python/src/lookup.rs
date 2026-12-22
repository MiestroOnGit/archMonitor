//! The project class that a name in a file stands for.

use crate::pending::Pending;
use crate::syntax::resolve_alias;
use archmonitor_plugin_api::{LanguageFacts, TypeFact, TypeId};
use std::path::Path;

pub(crate) fn lookup_type(
    facts: &LanguageFacts,
    file: &Path,
    base: &str,
    pending: &Pending,
) -> Option<TypeId> {
    let aliases = pending.aliases.get(file);
    let resolved = aliases
        .map(|map| resolve_alias(base, map))
        .unwrap_or_else(|| base.to_string());
    let simple = resolved.rsplit('.').next().unwrap_or(&resolved);
    let candidates = matching_types(facts, simple, &resolved, base);
    if candidates.is_empty() {
        return None;
    }
    if let Some(same_file) = candidates.iter().find(|ty| ty.file == file) {
        return Some(same_file.id.clone());
    }
    if let Some(id) = lookup_via_edge(facts, file, &resolved, base, simple, &candidates) {
        return Some(id);
    }
    unique_or_same_dir(candidates, file)
}

fn matching_types<'a>(
    facts: &'a LanguageFacts,
    simple: &str,
    resolved: &str,
    base: &str,
) -> Vec<&'a TypeFact> {
    facts
        .types
        .iter()
        .filter(|ty| {
            ty.name == simple || ty.qualified_name == resolved || ty.qualified_name == base
        })
        .collect()
}

fn lookup_via_edge(
    facts: &LanguageFacts,
    file: &Path,
    resolved: &str,
    base: &str,
    simple: &str,
    candidates: &[&TypeFact],
) -> Option<TypeId> {
    let edge_file = facts.edges.iter().find(|edge| {
        edge.from_file == file && edge_matches_base(edge, resolved, base, simple, candidates)
    })?;
    let path = edge_file.to_file.as_ref()?;
    candidates
        .iter()
        .find(|ty| ty.file == *path)
        .map(|ty| ty.id.clone())
}

fn edge_matches_base(
    edge: &archmonitor_plugin_api::EdgeFact,
    resolved: &str,
    base: &str,
    simple: &str,
    candidates: &[&TypeFact],
) -> bool {
    if edge.raw_target == resolved || edge.raw_target == base {
        return true;
    }
    edge.to_file
        .as_ref()
        .map(|path| {
            candidates
                .iter()
                .any(|ty| ty.file == *path && ty.name == simple)
        })
        .unwrap_or(false)
}

fn unique_or_same_dir(mut candidates: Vec<&TypeFact>, file: &Path) -> Option<TypeId> {
    if candidates.len() == 1 {
        return Some(candidates.remove(0).id.clone());
    }
    candidates
        .into_iter()
        .find(|ty| ty.file.parent() == file.parent())
        .map(|ty| ty.id.clone())
}

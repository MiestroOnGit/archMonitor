//! The project class that a name in a file stands for.

use archmonitor_plugin_api::{LanguageFacts, TypeFact, TypeId};
use std::path::Path;

pub(crate) fn lookup_type(facts: &LanguageFacts, file: &Path, name: &str) -> Option<TypeId> {
    lookup_with(facts, file, name, || None)
}

pub(crate) fn lookup_with(
    facts: &LanguageFacts,
    file: &Path,
    name: &str,
    indexed: impl FnOnce() -> Option<TypeId>,
) -> Option<TypeId> {
    let simple = name.rsplit("::").next().unwrap_or(name);
    let candidates: Vec<&TypeFact> = facts
        .types
        .iter()
        .filter(|ty| ty.qualified_name == name || ty.name == simple)
        .collect();
    if let [only] = candidates.as_slice() {
        if only.qualified_name == name {
            return Some(only.id.clone());
        }
        return indexed().or_else(|| Some(only.id.clone()));
    }
    if let Some(target) = indexed() {
        // A fully qualified source reference already picks its declaration.
        if name.contains("::") {
            let mut exact = candidates.iter().filter(|ty| ty.qualified_name == name);
            if let (Some(only), None) = (exact.next(), exact.next()) {
                return Some(only.id.clone());
            }
        }
        return Some(target);
    }
    if candidates.is_empty() {
        return None;
    }
    if let Some(same) = same_file_candidate(&candidates, file, name, simple) {
        return Some(same);
    }
    if let Some(included) = included_candidate(facts, file, &candidates) {
        return Some(included);
    }
    candidates
        .into_iter()
        .find(|ty| ty.file.parent() == file.parent())
        .map(|ty| ty.id.clone())
}

fn same_file_candidate(
    candidates: &[&TypeFact],
    file: &Path,
    name: &str,
    simple: &str,
) -> Option<TypeId> {
    candidates
        .iter()
        .find(|ty| ty.file == file && (ty.qualified_name == name || ty.name == simple))
        .map(|ty| ty.id.clone())
}

fn included_candidate(
    facts: &LanguageFacts,
    file: &Path,
    candidates: &[&TypeFact],
) -> Option<TypeId> {
    let edge = facts.edges.iter().find(|edge| {
        edge.from_file == file
            && edge
                .to_file
                .as_ref()
                .map(|path| candidates.iter().any(|ty| ty.file == *path))
                .unwrap_or(false)
    })?;
    let path = edge.to_file.as_ref()?;
    candidates
        .iter()
        .find(|ty| ty.file == *path)
        .map(|ty| ty.id.clone())
}

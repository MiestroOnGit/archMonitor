//! The project class that a name in a file stands for.

use archmonitor_plugin_api::{LanguageFacts, TypeFact, TypeId};
use std::path::Path;

pub(crate) fn lookup_type(facts: &LanguageFacts, file: &Path, name: &str) -> Option<TypeId> {
    let simple = name.rsplit("::").next().unwrap_or(name);
    let candidates: Vec<&TypeFact> = facts
        .types
        .iter()
        .filter(|ty| ty.qualified_name == name || ty.name == simple)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    if let Some(same) = same_file_candidate(&candidates, file, name, simple) {
        return Some(same);
    }
    if let Some(included) = included_candidate(facts, file, &candidates) {
        return Some(included);
    }
    unique_or_same_dir(candidates, file)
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

fn unique_or_same_dir(candidates: Vec<&TypeFact>, file: &Path) -> Option<TypeId> {
    if candidates.len() == 1 {
        return Some(candidates[0].id.clone());
    }
    candidates
        .into_iter()
        .find(|ty| ty.file.parent() == file.parent())
        .map(|ty| ty.id.clone())
}

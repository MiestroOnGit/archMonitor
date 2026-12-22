use crate::arity::metadata_name;
use archmonitor_plugin_api::{LanguageFacts, TypeFact, TypeId, TypeKind};
use std::collections::BTreeMap;

pub(crate) fn merge_partial_types(facts: &mut LanguageFacts) {
    let originals = facts.types.clone();
    let canonical = canonical_by_name(&originals);
    let id_map = id_map(&originals, &canonical);
    facts.types = canonical.into_values().collect();
    rewrite_parents(facts, &id_map);
    rewrite_injections(facts, &id_map);
}

/// One entry per type. `Option` and `Option<T>` are two types.
fn canonical_by_name(types: &[TypeFact]) -> BTreeMap<String, TypeFact> {
    let mut canonical: BTreeMap<String, TypeFact> = BTreeMap::new();
    for ty in types {
        canonical
            .entry(metadata_name(ty).to_string())
            .and_modify(|existing| merge_part(existing, ty))
            .or_insert_with(|| ty.clone());
    }
    canonical
}

/// Keep the first declaration. One `abstract` part makes the whole type abstract.
fn merge_part(existing: &mut TypeFact, part: &TypeFact) {
    let is_abstract = [&*existing, part]
        .iter()
        .any(|ty| ty.kind == TypeKind::AbstractClass);
    if is_earlier(part, existing) {
        *existing = part.clone();
    }
    if is_abstract {
        existing.kind = TypeKind::AbstractClass;
        existing.is_contract = true;
        existing.is_concrete = false;
    }
}

fn is_earlier(candidate: &TypeFact, current: &TypeFact) -> bool {
    candidate.file < current.file
        || (candidate.file == current.file && candidate.line < current.line)
}

fn id_map(types: &[TypeFact], canonical: &BTreeMap<String, TypeFact>) -> BTreeMap<String, TypeId> {
    let mut map = BTreeMap::new();
    for ty in types {
        if let Some(target) = canonical.get(metadata_name(ty)) {
            map.insert(ty.id.as_str().to_string(), target.id.clone());
        }
    }
    map
}

fn rewrite_parents(facts: &mut LanguageFacts, id_map: &BTreeMap<String, TypeId>) {
    for ty in &mut facts.types {
        if let Some(parent) = &ty.parent_type {
            if let Some(mapped) = id_map.get(parent.as_str()) {
                ty.parent_type = Some(mapped.clone());
            }
        }
    }
}

fn rewrite_injections(facts: &mut LanguageFacts, id_map: &BTreeMap<String, TypeId>) {
    for injection in &mut facts.injections {
        if let Some(mapped) = id_map.get(injection.type_id.as_str()) {
            injection.type_id = mapped.clone();
        }
    }
}

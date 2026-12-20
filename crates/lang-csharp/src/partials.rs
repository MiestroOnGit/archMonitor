use archmonitor_plugin_api::{LanguageFacts, TypeFact, TypeId};
use std::collections::BTreeMap;

pub(crate) fn merge_partial_types(facts: &mut LanguageFacts) {
    let originals = facts.types.clone();
    let canonical = canonical_by_name(&originals);
    let id_map = id_map(&originals, &canonical);
    facts.types = canonical.into_values().collect();
    rewrite_parents(facts, &id_map);
    rewrite_injections(facts, &id_map);
}

fn canonical_by_name(types: &[TypeFact]) -> BTreeMap<String, TypeFact> {
    let mut canonical: BTreeMap<String, TypeFact> = BTreeMap::new();
    for ty in types {
        canonical
            .entry(ty.qualified_name.clone())
            .and_modify(|existing| {
                if is_earlier(ty, existing) {
                    *existing = ty.clone();
                }
            })
            .or_insert_with(|| ty.clone());
    }
    canonical
}

fn is_earlier(candidate: &TypeFact, current: &TypeFact) -> bool {
    candidate.file < current.file
        || (candidate.file == current.file && candidate.line < current.line)
}

fn id_map(types: &[TypeFact], canonical: &BTreeMap<String, TypeFact>) -> BTreeMap<String, TypeId> {
    let mut map = BTreeMap::new();
    for ty in types {
        if let Some(target) = canonical.get(&ty.qualified_name) {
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

pub(crate) fn canonical_type<'a>(
    types: &'a [TypeFact],
    original: &TypeFact,
) -> Option<&'a TypeFact> {
    types
        .iter()
        .find(|ty| ty.qualified_name == original.qualified_name)
}

//! Supertypes that a related language declares, such as a Java interface that a
//! Kotlin class implements.

use super::{ArchGraph, SHARED_PACKAGES};
use archmonitor_plugin_api::{
    ImplementationFact, LanguageFacts, LanguageId, SupertypeFact, TypeId,
};
use std::collections::HashMap;

type Family = [&'static str];

/// Link the supertypes that no frontend could resolve alone. A name that no
/// related language declares belongs to a library and is dropped.
pub(super) fn link_supertypes(graph: &mut ArchGraph, facts: &[LanguageFacts]) {
    for item in facts.iter().filter(|item| !item.supertypes.is_empty()) {
        let Some(family) = family_of(&item.language) else {
            continue;
        };
        let types = types_by_name(graph, family);
        let links: Vec<ImplementationFact> = item
            .supertypes
            .iter()
            .flat_map(|supertype| links(supertype, &types))
            .collect();
        graph.implementations.extend(links);
    }
}

fn family_of(language: &LanguageId) -> Option<&'static Family> {
    let mut families = SHARED_PACKAGES.iter().copied();
    families.find(|family| family.contains(&language.as_str()))
}

fn types_by_name(graph: &ArchGraph, family: &Family) -> HashMap<String, Vec<TypeId>> {
    let mut types: HashMap<String, Vec<TypeId>> = HashMap::new();
    for ty in graph.types.values() {
        if family.contains(&ty.language.as_str()) {
            let named = types.entry(ty.qualified_name.clone()).or_default();
            named.push(ty.id.clone());
        }
    }
    types
}

/// Several source sets may declare the name. The source does not show which one a
/// build uses, so the type implements them all.
fn links(
    supertype: &SupertypeFact,
    types: &HashMap<String, Vec<TypeId>>,
) -> Vec<ImplementationFact> {
    let mut names = supertype.names.iter();
    let contracts = names.find_map(|name| types.get(name));
    let contracts = contracts.into_iter().flatten();
    contracts
        .filter(|contract| **contract != supertype.implementor)
        .map(|contract| ImplementationFact {
            implementor: supertype.implementor.clone(),
            contract: contract.clone(),
            file: supertype.file.clone(),
            line: supertype.line,
        })
        .collect()
}

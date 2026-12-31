//! Which types of the project implement which of its traits.

use crate::index::ModuleIndex;
use crate::lookup::{lookup_type, lookup_type_fact};
use crate::pending::{Collected, Implementor, PendingImpl};
use archmonitor_plugin_api::{
    slash_path, ImplementationFact, LanguageFacts, LanguageId, LinkUse, SourceLinks, TypeFact,
    TypeId,
};
use extract_common::keep_first_declarations;
use std::collections::HashSet;

pub(crate) fn resolve_impls(
    index: &ModuleIndex,
    collected: &Collected,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let mut open: HashSet<TypeId> = traits_from_calls(index, collected, &facts.types).collect();
    let mut found = Vec::new();
    for pending in &collected.impls {
        let types = &facts.types;
        let linked_trait = || {
            collected
                .definition(
                    links,
                    pending.trait_site.as_ref(),
                    LinkUse::Type,
                    pending.trait_path.last(),
                )
                .filter(|ty| ty.is_contract)
        };
        let Some(contract) = lookup_type(index, types, pending, &pending.trait_path, linked_trait)
        else {
            continue;
        };
        let Implementor::Type { path, text } = &pending.implementor else {
            open.insert(contract.id.clone());
            continue;
        };
        // `impl Port for dyn Other` is for the trait object, not for its types.
        let linked_type = || {
            collected
                .definition(
                    links,
                    pending.type_site.as_ref(),
                    LinkUse::Type,
                    path.last(),
                )
                .filter(|ty| ty.is_concrete)
        };
        let own = lookup_type(index, types, pending, path, linked_type).filter(|ty| ty.is_concrete);
        let foreign = || Some(foreign_id(pending, text.as_deref()?));
        let Some(implementor) = own.map(|ty| ty.id.clone()).or_else(foreign) else {
            continue;
        };
        found.push(ImplementationFact {
            implementor,
            contract: contract.id.clone(),
            file: pending.from_file.clone(),
            line: pending.line,
        });
    }
    // A trait with an implementer for each type that fits has no number of them.
    for ty in facts.types.iter_mut().filter(|ty| open.contains(&ty.id)) {
        ty.is_contract = false;
    }
    facts.implementations = found;
    keep_first_declarations(&mut facts.types);
}

/// An id for `u8`, `Vec<T>`, and other types that the project does not declare.
fn foreign_id(pending: &PendingImpl, text: &str) -> TypeId {
    let file = slash_path(&pending.from_file);
    TypeId::new(&LanguageId::rust(), &file, text, pending.line)
}

/// Traits of the project that calls of such macros implement.
fn traits_from_calls<'a>(
    index: &'a ModuleIndex,
    collected: &'a Collected,
    types: &'a [TypeFact],
) -> impl Iterator<Item = TypeId> + 'a {
    let calls = collected.macro_calls.iter();
    calls
        .filter(|call| collected.trait_macros.contains(&call.name))
        .flat_map(|call| call.words.iter().map(move |word| (call, word)))
        .filter_map(move |(call, word)| {
            let path = std::slice::from_ref(word);
            lookup_type_fact(index, types, &call.from_module, path, &call.aliases, || {
                None
            })
        })
        .map(|ty| ty.id.clone())
}

//! Resolve TypeScript imports, aliases, and implementation targets.

use crate::contracts::{resolve_implementations, ImplementationInputs};
use crate::injections::PLAIN_TYPES;
use crate::pending::PendingFacts;
use archmonitor_plugin_api::{ExtractContext, LanguageFacts, LanguageId, SourceLinks};
use extract_common::ecma::resolve_imports;

pub fn resolve_pending(
    cx: &ExtractContext,
    language: &LanguageId,
    pending: PendingFacts,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    facts.packages = pending.packages.into_values().collect();
    facts.types = pending.types;
    facts.injections = pending.injections;
    pending
        .data_types
        .drop_indexed(&PLAIN_TYPES, facts, links, &pending.injection_sites);

    resolve_imports(cx, language, pending.imports, links, facts);
    let resolved_imports = facts
        .edges
        .iter()
        .filter_map(|edge| {
            Some((
                (edge.from_file.clone(), edge.raw_target.clone()),
                edge.to_file.clone()?,
            ))
        })
        .collect();
    let inputs = ImplementationInputs {
        bindings: &pending.bindings,
        resolved_imports: &resolved_imports,
        pending: &pending.implementations,
        shapes: &pending.interfaces,
        declarations: &pending.declarations,
        aliases: &pending.aliases,
        data_types: &pending.data_types,
        links,
    };
    resolve_implementations(&inputs, facts);
}

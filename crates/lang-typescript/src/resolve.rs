//! Resolve TypeScript imports, aliases, and implementation targets.

use crate::contracts::{resolve_implementations, ImplementationInputs};
use crate::injections::PLAIN_TYPES;
use crate::merged::Merged;
use crate::pending::PendingFacts;
use archmonitor_plugin_api::{ExtractContext, LanguageFacts, LanguageId, LinkUse, SourceLinks};
use extract_common::ecma::resolve_imports;

pub fn resolve_pending(
    cx: &ExtractContext,
    language: &LanguageId,
    mut pending: PendingFacts,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    facts.packages = pending.packages.into_values().collect();
    facts.types = pending.types;
    facts.injections = pending.injections;
    resolve_imports(cx, language, pending.imports, links, facts);
    let resolved_imports: std::collections::HashMap<_, _> = facts
        .edges
        .iter()
        .filter_map(|edge| {
            Some((
                (edge.from_file.clone(), edge.raw_target.clone()),
                edge.to_file.clone()?,
            ))
        })
        .collect();
    if let Some(links) = links {
        let declarations: std::collections::HashSet<_> = facts
            .types
            .iter()
            .filter(|ty| !ty.is_nested)
            .map(|ty| (&ty.file, &ty.name))
            .collect();
        for binding in &pending.bindings {
            let key = (binding.file.clone(), binding.specifier.clone());
            let Some(file) = resolved_imports.get(&key) else {
                continue;
            };
            if binding.local_name != binding.imported_name
                || !declarations.contains(&(file, &binding.local_name))
            {
                pending
                    .data_types
                    .note_alias(&binding.file, &binding.local_name);
            }
        }
        if !pending.aliases.is_empty() {
            let files = cx
                .files
                .iter()
                .map(|f| (&f.relative_path, &f.contents))
                .collect();
            register_aliases(&pending.aliases, &pending.data_types, files, links);
        }
    }
    let merged = Merged::collect(
        &facts.types,
        &pending.declarations,
        &pending.interfaces,
        &mut pending.data_types,
    );
    let data = links.map(|links| merged.links(links, LinkUse::Injection));
    pending.data_types.drop_indexed(
        &PLAIN_TYPES,
        facts,
        data.as_ref().map(|l| l as &dyn SourceLinks),
        &pending.injection_sites,
    );
    let contracts = links.map(|links| merged.links(links, LinkUse::Type));
    let inputs = ImplementationInputs {
        bindings: &pending.bindings,
        resolved_imports: &resolved_imports,
        pending: &pending.implementations,
        shapes: &pending.interfaces,
        declarations: &pending.declarations,
        aliases: &pending.aliases,
        data_types: &pending.data_types,
        links: contracts.as_ref().map(|l| l as &dyn SourceLinks),
    };
    resolve_implementations(&inputs, facts);
}

fn register_aliases(
    aliases: &[(archmonitor_plugin_api::Site, archmonitor_plugin_api::Site)],
    data: &extract_common::DataTypes,
    files: std::collections::HashMap<&std::path::PathBuf, &String>,
    links: &dyn SourceLinks,
) {
    for (alias, reference) in aliases {
        let name = files
            .get(&reference.file)
            .and_then(|text| text.get(reference.bytes.clone()));
        if name.is_some_and(|name| data.has_alias(&reference.file, name)) {
            links.local_alias(alias, reference);
        }
    }
}

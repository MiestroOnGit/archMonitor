use crate::implementations::resolve_implementations;
use crate::imports::resolve_imports;
use crate::index::TypeIndex;
use crate::packages::finalize_packages;
use crate::syntax::PLAIN_TYPES;
use crate::Pending;
use archmonitor_plugin_api::{ExtractContext, LanguageFacts, LanguageId, SourceFile, SourceLinks};
use extract_common::JvmPeers;

pub fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: Pending,
    links: Option<&dyn SourceLinks>,
    facts: &mut LanguageFacts,
) {
    finalize_packages(facts);
    let kotlin = JvmPeers::new(&cx.files, LanguageId::kotlin());
    if kotlin.present() && links.is_some() {
        facts.sites.declarations.extend(
            pending
                .declarations
                .iter()
                .map(|(site, &at)| (site.clone(), facts.types[at].id.clone())),
        );
    } else {
        facts.sites.data.clear();
    }
    kotlin.filter_injections(
        &pending.data_types,
        &PLAIN_TYPES,
        facts,
        links,
        &pending.injections,
    );
    let index = TypeIndex::new(facts, pending.declarations, links);
    resolve_imports(&kotlin, facts, &index, pending.imports);
    resolve_implementations(files, &kotlin, &index, facts);
    sort_facts(facts);
}

fn sort_facts(facts: &mut LanguageFacts) {
    facts.packages.sort_by(|a, b| a.name.cmp(&b.name));
    facts.types.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.qualified_name.cmp(&b.qualified_name))
    });
    facts.edges.sort_by(|a, b| {
        a.from_file
            .cmp(&b.from_file)
            .then(a.line.cmp(&b.line))
            .then(a.raw_target.cmp(&b.raw_target))
    });
    facts.implementations.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.implementor.as_str().cmp(b.implementor.as_str()))
            .then(a.contract.as_str().cmp(b.contract.as_str()))
    });
    facts.injections.sort_by(|a, b| {
        a.file
            .cmp(&b.file)
            .then(a.line.cmp(&b.line))
            .then(a.type_id.as_str().cmp(b.type_id.as_str()))
    });
    facts.unresolved.sort_by(|a, b| {
        a.from_file
            .cmp(&b.from_file)
            .then(a.line.cmp(&b.line))
            .then(a.target.cmp(&b.target))
    });
}

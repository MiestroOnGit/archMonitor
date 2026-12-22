use crate::implementations::resolve_implementations;
use crate::imports::resolve_imports;
use crate::packages::finalize_packages;
use crate::syntax::PLAIN_TYPES;
use archmonitor_plugin_api::{ExtractContext, LanguageFacts, LanguageId, SourceFile};
use extract_common::{DataTypes, JvmPeers};

pub fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    data_types: &DataTypes,
    facts: &mut LanguageFacts,
) {
    finalize_packages(facts);
    data_types.drop_collaborators(&PLAIN_TYPES, facts);
    let kotlin = JvmPeers::new(&cx.files, LanguageId::kotlin());
    resolve_imports(&kotlin, facts);
    resolve_implementations(files, &kotlin, facts);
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

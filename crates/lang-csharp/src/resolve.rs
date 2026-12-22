use crate::implementations::resolve_implementations;
use crate::imports::{file_usings, resolve_imports, UsingDirective};
use crate::packages::finalize_packages;
use crate::partials::merge_partial_types;
use crate::syntax::PLAIN_TYPES;
use archmonitor_plugin_api::{ExtractContext, LanguageFacts, SourceFile};
use extract_common::{for_each_parsed, DataTypes};

pub fn resolve(
    _cx: &ExtractContext,
    files: &[SourceFile],
    data_types: &DataTypes,
    facts: &mut LanguageFacts,
) {
    finalize_packages(facts);
    data_types.drop_collaborators(&PLAIN_TYPES, facts);
    let originals = facts.types.clone();
    merge_partial_types(facts);
    resolve_imports(facts);
    let global_usings = collect_global_usings(files);
    resolve_implementations(files, facts, &originals, &global_usings);
    sort_facts(facts);
}

fn collect_global_usings(files: &[SourceFile]) -> Vec<UsingDirective> {
    // Few files have global usings, and only those need another parse.
    let candidates: Vec<SourceFile> = files
        .iter()
        .filter(|file| file.contents.contains("global"))
        .cloned()
        .collect();
    let mut usings: Vec<UsingDirective> = Vec::new();
    let language = tree_sitter_c_sharp::LANGUAGE.into();
    for_each_parsed(&candidates, &language, |file, tree| {
        for item in file_usings(tree.root_node(), &file.contents) {
            let known = usings
                .iter()
                .any(|existing| existing.target == item.target && existing.alias == item.alias);
            if item.global && !known {
                usings.push(item);
            }
        }
    });
    usings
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

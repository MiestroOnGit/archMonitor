use crate::extract::Declared;
use crate::implementations::resolve_implementations;
use crate::packages::finalize_packages;
use crate::partials::merge_partial_types;
use crate::syntax::PLAIN_TYPES;
use archmonitor_plugin_api::{
    Candidates, LanguageFacts, LinkQuestion, LinkRequest, LinkUse, Site, SourceFile, SourceLinks,
};
use std::path::PathBuf;

pub(crate) fn resolve(
    files: &[SourceFile],
    declared: &Declared,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    finalize_packages(facts);
    let data_links = links.map(|links| DataLinks { declared, links });
    let data = data_links.as_ref().map(|l| l as &dyn SourceLinks);
    declared
        .data_types
        .drop_indexed(&PLAIN_TYPES, facts, data, &declared.injections);
    let originals = facts.types.clone();
    merge_partial_types(facts);
    resolve_implementations(files, facts, &originals, declared, links);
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

/// Partial records and partial services each have one metadata name. The data
/// filter indexes every original declaration, before their type ids are merged.
struct DataLinks<'a> {
    declared: &'a Declared,
    links: &'a dyn SourceLinks,
}

impl SourceLinks for DataLinks<'_> {
    fn definition(&self, site: &Site) -> Option<Site> {
        self.reference(site, LinkUse::Injection, false)
    }

    fn probe(&self, mut request: LinkRequest<'_>) -> Candidates {
        if request.question != LinkQuestion::Definition {
            return self.links.probe(request);
        }
        request.question = LinkQuestion::Declarations;
        let mut targets = self.links.probe(request);
        let names = &self.declared.types;
        if let Some(first) = targets.sites.first() {
            let name = names.get(first);
            if name.is_none() || targets.sites.iter().any(|part| names.get(part) != name) {
                self.links.finish(request, false);
                return Candidates::default();
            }
            targets.sites.truncate(1);
        }
        targets
    }

    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        self.links.module_file(site)
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.links.implementation_targets(site)
    }
}

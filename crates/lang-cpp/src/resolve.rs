use crate::contracts::resolve_contracts;
use crate::lookup::lookup_type;
use crate::pending::{Pending, PendingCtor};
use crate::plain::PLAIN_TYPES;
use archmonitor_plugin_api::{
    ExtractContext, InjectionFact, InjectionSite, LanguageFacts, LanguageId, Site, SourceFile,
    SourceLinks, TypeId, TypeKind,
};
use extract_common::c_family::{build_directory_packages, resolve_includes};
use extract_common::DataTypes;
use std::collections::HashSet;

pub(crate) fn resolve(
    cx: &ExtractContext,
    files: &[SourceFile],
    pending: &Pending,
    links: Option<&dyn SourceLinks>,
    facts: &mut LanguageFacts,
) {
    facts.packages = build_directory_packages(LanguageId::cpp(), files);
    resolve_includes(
        &LanguageId::cpp(),
        cx,
        files,
        &pending.includes,
        links,
        facts,
    );
    resolve_contracts(pending, facts, links);
    let sites = resolve_constructors(pending, facts, links.is_some());
    let mut data_types = DataTypes::default();
    for ty in facts.types.iter().filter(|ty| ty.kind == TypeKind::Enum) {
        data_types.declare_at(&ty.name, Vec::new(), pending.declarations[&ty.id].clone());
    }
    if let Some(links) = links {
        data_types.link_aliases(&pending.aliases, links);
    }
    data_types.drop_indexed(&PLAIN_TYPES, facts, links, &sites);
}

/// One injection for each constructor, in the order of the source, so every
/// run gives the same facts.
fn resolve_constructors(
    pending: &Pending,
    facts: &mut LanguageFacts,
    indexed: bool,
) -> Vec<Vec<Option<Site>>> {
    let mut sites = Vec::new();
    let constructors: Vec<(TypeId, &PendingCtor)> = pending
        .constructors
        .iter()
        .filter_map(|ctor| Some((constructor_type_id(facts, ctor)?, ctor)))
        .collect();
    // The declarations of a class whose constructors have a body somewhere
    // would only repeat them.
    let defined: HashSet<&TypeId> = constructors
        .iter()
        .filter(|(_, ctor)| ctor.is_definition)
        .map(|(type_id, _)| type_id)
        .collect();
    for (type_id, ctor) in &constructors {
        if ctor.is_definition || !defined.contains(type_id) {
            facts.injections.push(constructor_injection(type_id, ctor));
            if indexed {
                let site = |span| Site::new(&ctor.file, span);
                sites.push(
                    ctor.collaborators
                        .iter()
                        .map(|p| p.span.clone().map(site))
                        .collect(),
                );
            }
        }
    }
    sites
}

fn constructor_type_id(facts: &LanguageFacts, ctor: &PendingCtor) -> Option<TypeId> {
    lookup_type(facts, &ctor.file, &ctor.qualified_class)
        .or_else(|| lookup_type(facts, &ctor.file, &ctor.class_name))
}

fn constructor_injection(type_id: &TypeId, ctor: &PendingCtor) -> InjectionFact {
    InjectionFact {
        type_id: type_id.clone(),
        site: InjectionSite::Constructor,
        collaborator_count: ctor.collaborators.len() as u32,
        collaborators: ctor.collaborators.iter().map(|p| p.label.clone()).collect(),
        file: ctor.file.clone(),
        line: ctor.line,
    }
}

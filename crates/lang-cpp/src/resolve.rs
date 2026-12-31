use crate::contracts::resolve_contracts;
use crate::lookup::{lookup_type, lookup_with};
use crate::pending::{Pending, PendingCtor};
use crate::plain::PLAIN_TYPES;
use archmonitor_plugin_api::{
    ExtractContext, InjectionFact, InjectionSite, LanguageFacts, LanguageId, LinkUse, Site,
    SourceFile, SourceLinks, TypeId, TypeKind,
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
    if let Some(links) = links {
        for (alias, rhs) in &pending.aliases {
            links.local_alias(alias, rhs);
        }
    }
    resolve_contracts(pending, facts, links);
    let sites = resolve_constructors(pending, facts, links);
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
    links: Option<&dyn SourceLinks>,
) -> Vec<Vec<Option<Site>>> {
    let mut sites = Vec::new();
    let constructors: Vec<(TypeId, &PendingCtor)> = pending
        .constructors
        .iter()
        .filter_map(|ctor| Some((constructor_type_id(pending, facts, ctor, links)?, ctor)))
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
            let (injection, spans) = constructor_injection(type_id, ctor, links);
            facts.injections.push(injection);
            sites.push(spans);
        }
    }
    sites
}

fn constructor_type_id(
    pending: &Pending,
    facts: &LanguageFacts,
    ctor: &PendingCtor,
    links: Option<&dyn SourceLinks>,
) -> Option<TypeId> {
    let owner = || {
        let target = links?.reference(ctor.owner.as_ref()?, LinkUse::Injection, false)?;
        facts
            .types
            .iter()
            .find(|ty| {
                ty.name == ctor.class_name && pending.declarations.get(&ty.id) == Some(&target)
            })
            .map(|ty| ty.id.clone())
    };
    lookup_with(facts, &ctor.file, &ctor.qualified_class, owner)
        .or_else(|| lookup_type(facts, &ctor.file, &ctor.class_name))
}

fn constructor_injection(
    type_id: &TypeId,
    ctor: &PendingCtor,
    links: Option<&dyn SourceLinks>,
) -> (InjectionFact, Vec<Option<Site>>) {
    let (collaborators, spans): (Vec<_>, _) = ctor
        .collaborators
        .iter()
        .filter_map(|parameter| {
            let span = links
                .and(parameter.span.clone())
                .map(|span| Site::new(&ctor.file, span));
            if parameter.plain
                && !span
                    .as_ref()
                    .zip(links)
                    .is_some_and(|(s, l)| PLAIN_TYPES.has_project_type(&parameter.label, s, l))
            {
                return None;
            }
            Some((parameter.label.clone(), span))
        })
        .unzip();
    (
        InjectionFact {
            type_id: type_id.clone(),
            site: InjectionSite::Constructor,
            collaborator_count: collaborators.len() as u32,
            collaborators,
            file: ctor.file.clone(),
            line: ctor.line,
        },
        spans,
    )
}

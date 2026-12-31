//! Supertypes that a related language declares, such as a Java interface that a
//! Kotlin class implements.

use super::{ArchGraph, SHARED_PACKAGES};
use archmonitor_plugin_api::{
    ImplementationFact, InjectionSite, LanguageFacts, LanguageId, Site, SupertypeFact, TypeFact,
    TypeId,
};
use archmonitor_plugin_api::{LinkQuestion, LinkRequest, LinkUse, SourceLinks};
use std::collections::{HashMap, HashSet};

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

/// Validate references across the two JVM frontends before package names are
/// merged. Source resolution remains authoritative about the route and scope.
pub(crate) fn resolve_peers(facts: &mut [LanguageFacts], links: Option<&dyn SourceLinks>) {
    let Some(links) = links else { return };
    let jvm = |item: &&mut LanguageFacts| matches!(item.language.as_str(), "java" | "kotlin");
    let mut items: Vec<_> = facts.iter_mut().filter(jvm).collect();
    if !items.iter().any(|f| {
        !f.sites.imports.is_empty() || !f.sites.parents.is_empty() || !f.sites.parameters.is_empty()
    }) {
        return;
    }
    let mut owners = HashMap::<String, Vec<Site>>::new();
    let mut declarations = HashMap::new();
    let mut names = HashSet::new();
    let mut data = HashSet::new();
    for item in &items {
        let by_id: HashMap<_, _> = item.types.iter().map(|ty| (&ty.id, ty)).collect();
        names.extend(item.types.iter().map(|ty| ty.qualified_name.clone()));
        for (site, id) in &item.sites.declarations {
            let Some(ty) = by_id.get(id).filter(|ty| ty.file == site.file) else {
                continue;
            };
            owners
                .entry(ty.qualified_name.clone())
                .or_default()
                .push(site.clone());
            declarations.insert(site.clone(), (*ty).clone());
            if item.sites.data.contains(site) {
                data.insert(site.clone());
            }
        }
    }
    // Resolve references only after both sets of declarations are known.
    for item in &mut items {
        resolve_imports(item, links, &owners, &declarations);
        let pending = std::mem::take(&mut item.supertypes);
        for (at, parent) in pending.into_iter().enumerate() {
            let targets = item
                .sites
                .parents
                .get(&at)
                .into_iter()
                .flatten()
                .filter_map(|site| declarations.get(site));
            let stars = item.sites.wildcard_parents.get(&at);
            if let Some(found) = checked_parent(&parent, targets, &names, stars) {
                item.implementations.push(found);
            } else {
                item.supertypes.push(parent);
            }
        }
        resolve_parameters(item, &data);
    }
}

fn resolve_imports(
    item: &mut LanguageFacts,
    links: &dyn SourceLinks,
    owners: &HashMap<String, Vec<Site>>,
    declarations: &HashMap<Site, TypeFact>,
) {
    for edge in &mut item.edges {
        let key = (edge.from_file.clone(), edge.line, edge.raw_target.clone());
        let Some(site) = item.sites.imports.get(&key) else {
            continue;
        };
        let Some((_, written)) = edge.to_package.as_str().split_once(':') else {
            continue;
        };
        let Some(member) = edge
            .raw_target
            .strip_prefix(written)
            .and_then(|s| s.strip_prefix('.'))
        else {
            continue;
        };
        let owner = format!("{written}.{}", member.split('.').next().unwrap_or_default());
        let candidates = owners.get(&owner);
        let local = candidates
            .is_some_and(|group| group.len() > 1 || edge.to_file.as_ref() != Some(&group[0].file));
        let req = LinkRequest::new(site, LinkUse::Import, LinkQuestion::Definition, local);
        let Some(target) = links.probe(req).unique() else {
            continue;
        };
        let Some(ty) = declarations
            .get(&target)
            .filter(|ty| ty.qualified_name == owner)
        else {
            links.finish(req, false);
            continue;
        };
        edge.to_package = ty.package_id.clone();
        edge.to_file = Some(ty.file.clone());
    }
}

fn checked_parent<'a>(
    parent: &SupertypeFact,
    targets: impl Iterator<Item = &'a TypeFact>,
    names: &HashSet<String>,
    stars: Option<&Vec<String>>,
) -> Option<ImplementationFact> {
    let name = parent
        .names
        .iter()
        .find(|name| names.contains(name.as_str()))?;
    let alternatives = stars.filter(|candidates| candidates.contains(name));
    let mut matches = targets.filter(|ty| {
        ty.id != parent.implementor
            && (name == &ty.qualified_name
                || alternatives.is_some_and(|options| options.contains(&ty.qualified_name)))
    });
    let ty = matches.next()?;
    matches
        .all(|other| ty.id == other.id)
        .then(|| ImplementationFact {
            implementor: parent.implementor.clone(),
            contract: ty.id.clone(),
            file: parent.file.clone(),
            line: parent.line,
        })
}

fn resolve_parameters(item: &mut LanguageFacts, data: &HashSet<Site>) {
    if item.sites.parameters.is_empty() {
        return;
    }
    let mut positions = HashMap::new();
    for injection in &mut item.injections {
        let owner = injection.type_id.clone();
        let position = positions
            .entry((owner.clone(), injection.line))
            .or_insert(0);
        injection.collaborators.retain(|_| {
            let key = (owner.clone(), injection.line, *position);
            *position += 1;
            let targets = item.sites.parameters.get(&key);
            !targets.is_some_and(|targets| {
                !targets.is_empty() && targets.iter().all(|site| data.contains(site))
            })
        });
        injection.collaborator_count = injection.collaborators.len() as u32;
    }
    item.injections
        .retain(|it| it.site != InjectionSite::Field || it.collaborator_count > 0);
}

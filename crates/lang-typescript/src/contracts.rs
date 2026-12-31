//! Which interfaces are contracts, and what implements them.

use crate::pending::{ImportBinding, InterfaceShape, PendingImpl};
use archmonitor_plugin_api::{
    ImplementationFact, LanguageFacts, Site, SourceLinks, TypeFact, TypeId, TypeKind,
};
use extract_common::{DataTypes, TypeLookup};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) struct ImplementationInputs<'a> {
    pub(crate) bindings: &'a [ImportBinding],
    pub(crate) resolved_imports: &'a HashMap<(PathBuf, String), PathBuf>,
    pub(crate) pending: &'a [PendingImpl],
    pub(crate) shapes: &'a HashMap<TypeId, InterfaceShape>,
    pub(crate) declarations: &'a [(Site, TypeId)],
    pub(crate) aliases: &'a [(Site, Site)],
    pub(crate) data_types: &'a DataTypes,
    pub(crate) links: Option<&'a dyn SourceLinks>,
}

pub(crate) fn resolve_implementations(
    inputs: &ImplementationInputs<'_>,
    facts: &mut LanguageFacts,
) {
    let types = facts.types.clone();
    let finder = ContractFinder::new(&types, inputs);
    let found = finder.implementations(inputs);
    let with_methods = with_methods(inputs.shapes, &finder, &found);
    for ty in &mut facts.types {
        if ty.kind == TypeKind::Interface {
            let is_ambient = inputs.shapes.get(&ty.id).is_some_and(|s| s.is_ambient);
            let is_merged = finder.merged(&ty.id) != ty.id;
            ty.is_contract = !is_ambient && !is_merged && with_methods.contains(&ty.id);
        }
    }
    let contracts: HashSet<&TypeId> = facts
        .types
        .iter()
        .filter(|ty| ty.is_contract)
        .map(|ty| &ty.id)
        .collect();
    facts.implementations = found
        .into_iter()
        .filter(|item| contracts.contains(&item.contract))
        .collect();
}

/// Interfaces with a method of their own, of a merged declaration, or of a type
/// that they extend. Any other interface describes data or a function.
fn with_methods(
    shapes: &HashMap<TypeId, InterfaceShape>,
    finder: &ContractFinder<'_>,
    implementations: &[ImplementationFact],
) -> HashSet<TypeId> {
    let own = shapes.iter().filter(|(_, shape)| shape.has_method);
    let mut found: HashSet<TypeId> = own.map(|(id, _)| finder.merged(id)).collect();
    let is_class = |ty: &&TypeFact| ty.kind != TypeKind::Interface;
    let classes = finder.types.iter().filter(is_class);
    found.extend(classes.map(|ty| ty.id.clone()));
    let mut extended: HashMap<&TypeId, Vec<&TypeId>> = HashMap::new();
    for item in implementations {
        let extending = extended.entry(&item.contract).or_default();
        extending.push(&item.implementor);
    }
    let mut queue: Vec<TypeId> = found.iter().cloned().collect();
    while let Some(id) = queue.pop() {
        for extending in extended.get(&id).into_iter().flatten() {
            if found.insert((*extending).clone()) {
                queue.push((*extending).clone());
            }
        }
    }
    found
}

struct ContractFinder<'a> {
    types: &'a [TypeFact],
    lookup: TypeLookup<'a>,
    by_id: HashMap<&'a TypeId, &'a TypeFact>,
    by_site: HashMap<Site, &'a TypeId>,
    data_types: &'a DataTypes,
    bindings: HashMap<(&'a Path, &'a str), &'a ImportBinding>,
    resolved_imports: &'a HashMap<(PathBuf, String), PathBuf>,
}

impl<'a> ContractFinder<'a> {
    fn new(types: &'a [TypeFact], inputs: &ImplementationInputs<'a>) -> Self {
        let mut bindings = HashMap::new();
        for binding in inputs.bindings {
            let key = (binding.file.as_path(), binding.local_name.as_str());
            bindings.entry(key).or_insert(binding);
        }
        let mut by_site = inputs
            .declarations
            .iter()
            .map(|(site, id)| (site.clone(), id))
            .collect();
        if let Some(links) = inputs.links {
            DataTypes::include_aliases(&mut by_site, inputs.aliases, links);
        }
        Self {
            types,
            lookup: TypeLookup::new(types),
            by_id: types.iter().map(|ty| (&ty.id, ty)).collect(),
            by_site,
            data_types: inputs.data_types,
            bindings,
            resolved_imports: inputs.resolved_imports,
        }
    }

    /// The declaration that stands for all of the same name in one file. The
    /// compiler merges interfaces with each other and into a class.
    fn merged(&self, id: &TypeId) -> TypeId {
        let Some(ty) = self.by_id.get(id) else {
            return id.clone();
        };
        let same = self.lookup.qualified(&ty.qualified_name).iter();
        let same = same.filter(|other| other.file == ty.file && other.kind != TypeKind::Enum);
        let first = same.min_by_key(|other| (other.kind == TypeKind::Interface, other.line));
        first.map_or_else(|| id.clone(), |first| first.id.clone())
    }

    fn implementations(&self, inputs: &ImplementationInputs<'_>) -> Vec<ImplementationFact> {
        let mut found = Vec::new();
        let mut complete = HashMap::new();
        for item in inputs.pending {
            let parent = self.candidate(item, inputs.links);
            if inputs.links.is_some() {
                *complete.entry(&item.implementor).or_insert(true) &= parent.is_some();
            }
            let Some(ty) = parent else { continue };
            found.push(ImplementationFact {
                implementor: self.merged(&item.implementor),
                contract: self.merged(&ty.id),
                file: item.file.clone(),
                line: item.line,
            });
        }
        if let Some(links) = inputs.links {
            // A relationship cannot replace a complete set of explicit parents.
            let needs_links = |(_, id): &&(Site, TypeId)| complete.get(id) != Some(&true);
            for (site, id) in inputs.declarations.iter().filter(needs_links) {
                self.add_targets(links, site, id, &mut found);
            }
        }
        let mut seen = HashSet::new();
        found.retain(|item| {
            item.implementor != item.contract
                && (inputs.links.is_none()
                    || seen.insert((item.implementor.clone(), item.contract.clone())))
        });
        found
    }

    fn add_targets(
        &self,
        links: &dyn SourceLinks,
        site: &Site,
        id: &TypeId,
        found: &mut Vec<ImplementationFact>,
    ) {
        let ty = self.by_id[id];
        if ty.kind == TypeKind::Interface {
            return;
        }
        for target in links.implementation_targets(site) {
            // Only class and interface names were recorded, so a method cannot match.
            if let Some(parent) = self.by_site.get(&target) {
                found.push(ImplementationFact {
                    implementor: self.merged(id),
                    contract: self.merged(parent),
                    file: ty.file.clone(),
                    line: ty.line,
                });
            }
        }
    }

    fn candidate(&self, item: &PendingImpl, links: Option<&dyn SourceLinks>) -> Option<&TypeFact> {
        let written = item.contract_name.as_str();
        let name = written.rsplit('.').next()?.trim();
        let named = self.lookup.named(name);
        let mut local = named.iter().copied().filter(|ty| ty.file == item.file);
        if let Some((links, site)) = links.zip(item.contract_site.as_ref()) {
            // A qualified reference such as api.Store need not name the local Store.
            let exact = local.clone().filter(|ty| self.in_scope(ty, item));
            if let Some(found) = self
                .only(exact)
                .or_else(|| self.imported(item, written, true))
            {
                return Some(found);
            }
            let local_alias = self.data_types.has_alias(&item.file, written);
            let binding = self.bindings.get(&(item.file.as_path(), written));
            let project = binding.map_or(named.len() > 1, |binding| {
                self.resolved_imports
                    .contains_key(&(item.file.clone(), binding.specifier.clone()))
            });
            let target = if local_alias || project {
                links.project_definition(site)
            } else {
                links.definition(site)
            };
            if let Some(id) = target.as_ref().and_then(|site| self.by_site.get(site)) {
                return Some(self.by_id[id]);
            }
            if target.is_some() {
                links.rejected(site);
            }
        }
        let package = item.file.parent();
        let same_package = named.iter().filter(|ty| ty.file.parent() == package);
        local
            .next()
            .or_else(|| self.imported(item, name, false))
            .or_else(|| self.only(same_package.copied()))
            .or_else(|| self.only(named.iter().copied()))
    }

    /// Another namespace in the same file does not hide an import.
    fn in_scope(&self, ty: &TypeFact, item: &PendingImpl) -> bool {
        if ty.qualified_name == item.contract_name {
            return true;
        }
        let scope = self
            .by_id
            .get(&item.implementor)
            .and_then(|owner| owner.qualified_name.rsplit_once('.'));
        scope.is_some_and(|(scope, _)| {
            ty.qualified_name == format!("{scope}.{}", item.contract_name)
        })
    }

    fn imported(&self, item: &PendingImpl, name: &str, exact: bool) -> Option<&TypeFact> {
        let binding = self.bindings.get(&(item.file.as_path(), name))?;
        let key = (item.file.clone(), binding.specifier.clone());
        let target = self.resolved_imports.get(&key)?;
        let in_target = |name: &str| {
            let mut named = self.lookup.named(name).iter();
            named
                .find(|ty| ty.file == *target && (!exact || !ty.is_nested))
                .copied()
        };
        // A local alias may also name an unrelated declaration in the exporting file.
        let declared = in_target(&binding.imported_name);
        if exact {
            declared.filter(|_| binding.direct)
        } else {
            declared.or_else(|| in_target(name))
        }
    }

    /// The type, when all candidates are declarations of the same one.
    fn only<'b>(&self, candidates: impl Iterator<Item = &'b TypeFact>) -> Option<&'b TypeFact> {
        let candidates: Vec<&TypeFact> = candidates.collect();
        let first = candidates.first()?;
        let id = self.merged(&first.id);
        let is_same = candidates.iter().all(|ty| self.merged(&ty.id) == id);
        is_same.then_some(first)
    }
}

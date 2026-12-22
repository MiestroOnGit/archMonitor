//! Which interfaces are contracts, and what implements them.

use crate::pending::{ImportBinding, InterfaceShape, PendingImpl};
use archmonitor_plugin_api::{ImplementationFact, LanguageFacts, TypeFact, TypeId, TypeKind};
use extract_common::TypeLookup;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) struct ImplementationInputs<'a> {
    pub(crate) bindings: &'a [ImportBinding],
    pub(crate) resolved_imports: &'a HashMap<(PathBuf, String), PathBuf>,
    pub(crate) pending: &'a [PendingImpl],
    pub(crate) shapes: &'a HashMap<TypeId, InterfaceShape>,
}

pub(crate) fn resolve_implementations(
    inputs: &ImplementationInputs<'_>,
    facts: &mut LanguageFacts,
) {
    let types = facts.types.clone();
    let finder = ContractFinder::new(&types, inputs);
    let found: Vec<ImplementationFact> = inputs
        .pending
        .iter()
        .filter_map(|item| {
            Some(ImplementationFact {
                implementor: finder.merged(&item.implementor),
                contract: finder.find(item)?,
                file: item.file.clone(),
                line: item.line,
            })
        })
        .filter(|item| item.implementor != item.contract)
        .collect();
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
        Self {
            types,
            lookup: TypeLookup::new(types),
            by_id: types.iter().map(|ty| (&ty.id, ty)).collect(),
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

    fn find(&self, item: &PendingImpl) -> Option<TypeId> {
        self.candidate(item).map(|ty| self.merged(&ty.id))
    }

    fn candidate(&self, item: &PendingImpl) -> Option<&TypeFact> {
        let name = item.contract_name.as_str();
        let named = self.lookup.named(name);
        if let Some(found) = named.iter().find(|ty| ty.file == item.file) {
            return Some(found);
        }
        if let Some(found) = self.imported(item) {
            return Some(found);
        }
        let package = item.file.parent();
        let same_package = named.iter().filter(|ty| ty.file.parent() == package);
        self.only(same_package.copied())
            .or_else(|| self.only(named.iter().copied()))
    }

    fn imported(&self, item: &PendingImpl) -> Option<&TypeFact> {
        let name = item.contract_name.as_str();
        let binding = self.bindings.get(&(item.file.as_path(), name))?;
        let key = (item.file.clone(), binding.specifier.clone());
        let target = self.resolved_imports.get(&key)?;
        let in_target = |name: &str| {
            let mut named = self.lookup.named(name).iter();
            named.find(|ty| ty.file == *target).copied()
        };
        in_target(&binding.imported_name).or_else(|| in_target(name))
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

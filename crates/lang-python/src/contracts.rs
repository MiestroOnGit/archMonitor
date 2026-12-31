//! Which classes are contracts, and which classes implement them.

use crate::lookup::TypeLookup;
use crate::pending::{ClassMeta, Pending};
use archmonitor_plugin_api::{
    slash_path, ImplementationFact, LanguageFacts, LanguageId, SourceLinks, TypeFact, TypeId,
    TypeKind,
};
use extract_common::keep_first_declarations;
use std::collections::{BTreeSet, HashMap, HashSet};

pub(crate) fn resolve_contracts(
    pending: &Pending,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    let lookup = TypeLookup::new(facts, pending);
    let explicit = explicit_implementations(pending, &lookup, links);
    let registered = registered_implementations(pending, &lookup, links);
    let hierarchy = Hierarchy::new(pending, &explicit);
    let below_own_protocol = below_own_protocol(&explicit, &facts.types);
    for ty in &mut facts.types {
        let Some(meta) = pending.class_meta.get(&ty.id) else {
            continue;
        };
        let members = hierarchy.members(&ty.id);
        let is_protocol = meta.protocol && !below_own_protocol.contains(&ty.id);
        let is_direct = meta.direct_contract && (is_protocol || !meta.protocol);
        let is_abstract = is_direct || !members.missing().is_empty();
        ty.is_concrete = !is_abstract;
        ty.is_contract = is_abstract && !(is_protocol && is_shape(&members.methods));
        ty.kind = match (is_protocol, is_abstract) {
            (true, _) => TypeKind::Interface,
            (false, true) => TypeKind::AbstractClass,
            (false, false) => TypeKind::Class,
        };
    }
    let structural = structural_implementations(&hierarchy, &facts.types);
    keep_first_declarations(&mut facts.types);
    let mut seen = HashSet::new();
    facts.implementations = explicit
        .into_iter()
        .chain(registered)
        .chain(structural)
        .filter(|item| item.implementor != item.contract)
        .filter(|item| seen.insert((item.implementor.clone(), item.contract.clone())))
        .collect();
}

/// Classes below a class of the project that is called `Protocol`, for example one
/// that models a wire protocol. They have nothing to do with `typing.Protocol`.
fn below_own_protocol(explicit: &[ImplementationFact], types: &[TypeFact]) -> HashSet<TypeId> {
    let own = types.iter().filter(|ty| ty.name == "Protocol");
    let own: HashSet<&TypeId> = own.map(|ty| &ty.id).collect();
    let below = explicit.iter().filter(|item| own.contains(&item.contract));
    below.map(|item| item.implementor.clone()).collect()
}

/// A `Protocol` without methods describes data. One with only `__call__` is a
/// callback, which functions implement.
fn is_shape(methods: &BTreeSet<String>) -> bool {
    methods.iter().all(|name| name == "__call__")
}

fn explicit_implementations(
    pending: &Pending,
    lookup: &TypeLookup,
    links: Option<&dyn SourceLinks>,
) -> Vec<ImplementationFact> {
    let mut found = Vec::new();
    let mut missing = HashMap::new();
    for base in &pending.bases {
        let reference = links.zip(base.site.as_ref());
        if let Some(contract) = lookup.lookup_type(&base.file, &base.base, reference) {
            found.push(ImplementationFact {
                implementor: base.implementor.clone(),
                contract,
                file: base.file.clone(),
                line: base.line,
            });
        } else if reference.is_some() {
            missing.insert(&base.implementor, base.line);
        }
    }
    let Some(links) = links else { return found };
    for (site, id) in &pending.declarations {
        let Some(&line) = missing.get(id) else {
            continue;
        };
        let targets = links.implementation_targets(site);
        let parents = targets
            .iter()
            .filter_map(|target| lookup.declaration(target));
        found.extend(
            parents
                .filter(|&parent| parent != id)
                .map(|parent| ImplementationFact {
                    implementor: id.clone(),
                    contract: parent.clone(),
                    file: site.file.clone(),
                    line,
                }),
        );
    }
    found
}

/// `Port.register(Adapter)`. The adapter may be a library type.
fn registered_implementations(
    pending: &Pending,
    lookup: &TypeLookup,
    links: Option<&dyn SourceLinks>,
) -> Vec<ImplementationFact> {
    let registrations = pending.registrations.iter();
    registrations
        .filter_map(|item| {
            let contract = lookup.lookup_type(
                &item.file,
                &item.contract,
                links.zip(item.contract_site.as_ref()),
            )?;
            let own = lookup.lookup_type(
                &item.file,
                &item.implementor,
                links.zip(item.adapter_site.as_ref()),
            );
            let file = slash_path(&item.file);
            let foreign =
                || TypeId::new(&LanguageId::python(), &file, &item.implementor, item.line);
            Some(ImplementationFact {
                implementor: own.unwrap_or_else(foreign),
                contract,
                file: item.file.clone(),
                line: item.line,
            })
        })
        .collect()
}

/// Concrete classes with all methods of a `Protocol`, by name.
fn structural_implementations(
    hierarchy: &Hierarchy<'_>,
    types: &[TypeFact],
) -> Vec<ImplementationFact> {
    let concrete: Vec<(&TypeFact, BTreeSet<String>)> = types
        .iter()
        .filter(|ty| ty.is_concrete)
        .map(|ty| (ty, hierarchy.members(&ty.id).methods))
        .collect();
    let protocols = types
        .iter()
        .filter(|ty| ty.is_contract && ty.kind == TypeKind::Interface);
    protocols
        .flat_map(|protocol| {
            let wanted = hierarchy.members(&protocol.id).methods;
            let matching = concrete
                .iter()
                .filter(move |(_, methods)| methods.is_superset(&wanted));
            matching.map(|(ty, _)| ImplementationFact {
                implementor: ty.id.clone(),
                contract: protocol.id.clone(),
                file: ty.file.clone(),
                line: ty.line,
            })
        })
        .collect()
}

/// Project classes with their project bases.
struct Hierarchy<'a> {
    meta: &'a HashMap<TypeId, ClassMeta>,
    bases: HashMap<&'a TypeId, Vec<&'a TypeId>>,
}

/// What a class has, together with what it inherits.
#[derive(Default)]
struct Members {
    methods: BTreeSet<String>,
    abstract_names: BTreeSet<String>,
    defined_names: BTreeSet<String>,
}

impl Members {
    fn missing(&self) -> BTreeSet<&String> {
        self.abstract_names
            .difference(&self.defined_names)
            .collect()
    }
}

impl<'a> Hierarchy<'a> {
    fn new(pending: &'a Pending, explicit: &'a [ImplementationFact]) -> Self {
        let mut bases: HashMap<&TypeId, Vec<&TypeId>> = HashMap::new();
        for item in explicit {
            bases
                .entry(&item.implementor)
                .or_default()
                .push(&item.contract);
        }
        Self {
            meta: &pending.class_meta,
            bases,
        }
    }

    fn members(&self, id: &TypeId) -> Members {
        self.members_below(id, &mut HashSet::new())
    }

    /// `seen` stops a class that names itself as a base, through any others.
    fn members_below(&self, id: &TypeId, seen: &mut HashSet<TypeId>) -> Members {
        let mut found = Members::default();
        let Some(meta) = self.meta.get(id).filter(|_| seen.insert(id.clone())) else {
            return found;
        };
        for base in self.bases.get(id).into_iter().flatten() {
            let inherited = self.members_below(base, seen);
            found.methods.extend(inherited.methods);
            found.abstract_names.extend(inherited.abstract_names);
            found.defined_names.extend(inherited.defined_names);
        }
        // A class may make a method abstract that its base defines.
        found
            .defined_names
            .retain(|name| !meta.abstract_names.contains(name));
        found.methods.extend(meta.methods.iter().cloned());
        found.methods.remove("__init__");
        found
            .abstract_names
            .extend(meta.abstract_names.iter().cloned());
        found
            .defined_names
            .extend(meta.defined_names.iter().cloned());
        found
    }
}

use archmonitor_plugin_api::TypeFact;
use std::collections::{HashMap, HashSet};

/// Types by simple and by qualified name.
pub struct TypeLookup<'a> {
    by_name: HashMap<&'a str, Vec<&'a TypeFact>>,
    by_qualified: HashMap<&'a str, Vec<&'a TypeFact>>,
}

impl<'a> TypeLookup<'a> {
    pub fn new(types: &'a [TypeFact]) -> Self {
        let mut lookup = Self {
            by_name: HashMap::new(),
            by_qualified: HashMap::new(),
        };
        for ty in types {
            lookup.by_name.entry(&ty.name).or_default().push(ty);
            let qualified = lookup.by_qualified.entry(&ty.qualified_name);
            qualified.or_default().push(ty);
        }
        lookup
    }

    /// Types with this simple name, in their original order.
    pub fn named(&self, name: &str) -> &[&'a TypeFact] {
        self.by_name.get(name).map_or(&[], Vec::as_slice)
    }

    /// The type with this qualified name, unless several share it.
    pub fn unique_qualified(&self, name: &str) -> Option<TypeFact> {
        match self.by_qualified.get(name)?.as_slice() {
            [only] => Some((*only).clone()),
            _ => None,
        }
    }

    /// All types with this qualified name, in their original order.
    pub fn qualified(&self, name: &str) -> &[&'a TypeFact] {
        self.by_qualified.get(name).map_or(&[], Vec::as_slice)
    }

    /// The copies of the type with this qualified name. Two source trees may
    /// declare the same type, and one package then holds every copy. A name that
    /// several packages declare stands for different types, and gives none.
    pub fn copies(&self, name: &str) -> &[&'a TypeFact] {
        let found = self.qualified(name);
        if Self::share_a_package(found) {
            found
        } else {
            &[]
        }
    }

    /// Whether one package holds all of these types.
    pub fn share_a_package(types: &[&TypeFact]) -> bool {
        let mut packages = types.iter().map(|ty| &ty.package_id);
        let first = packages.next();
        packages.all(|package| Some(package) == first)
    }

    pub fn first_qualified(&self, name: &str) -> Option<&'a TypeFact> {
        self.by_qualified.get(name)?.first().copied()
    }
}

/// Conditional compilation may declare a contract once per branch, as in `#[cfg]`
/// or `#if`. Names lead to the first declaration, so only that one is a contract.
pub fn keep_first_declarations(types: &mut [TypeFact]) {
    let mut seen = HashSet::new();
    for ty in types.iter_mut().filter(|ty| ty.is_contract) {
        ty.is_contract = seen.insert((ty.file.clone(), ty.qualified_name.clone()));
    }
}

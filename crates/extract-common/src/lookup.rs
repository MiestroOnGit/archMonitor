use archmonitor_plugin_api::TypeFact;
use std::collections::HashMap;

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

    pub fn first_qualified(&self, name: &str) -> Option<&'a TypeFact> {
        self.by_qualified.get(name)?.first().copied()
    }
}

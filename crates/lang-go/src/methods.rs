//! Method sets, and which types satisfy which interfaces.

use crate::syntax::TypeRef;
use std::collections::{BTreeSet, HashMap};

/// Package name and type name.
pub(crate) type TypeKey = (String, String);

/// A method by name and by how many values go in and out. Types are left out,
/// because one type has different spellings in different packages.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Method {
    pub(crate) name: String,
    pub(crate) parameters: usize,
    pub(crate) results: usize,
}

impl Method {
    fn is_exported(&self) -> bool {
        self.name.starts_with(char::is_uppercase)
    }
}

/// What a type declaration contributes to its method set.
#[derive(Clone, Debug, Default)]
pub(crate) struct TypeShape {
    pub(crate) methods: BTreeSet<Method>,
    pub(crate) embedded: Vec<EmbeddedType>,
}

#[derive(Clone, Debug)]
pub(crate) enum EmbeddedType {
    /// As written in the source.
    Written(TypeRef),
    /// A type of this project.
    Project(TypeKey),
}

pub(crate) struct MethodSets<'a> {
    pub(crate) shapes: &'a HashMap<TypeKey, TypeShape>,
}

impl MethodSets<'_> {
    /// Own methods and those of embedded project types.
    pub(crate) fn of(&self, key: &TypeKey) -> BTreeSet<Method> {
        let mut found = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut queue = vec![key.clone()];
        while let Some(key) = queue.pop() {
            let Some(shape) = self.shapes.get(&key).filter(|_| seen.insert(key)) else {
                continue;
            };
            found.extend(shape.methods.iter().cloned());
            queue.extend(shape.embedded.iter().filter_map(|item| match item {
                EmbeddedType::Project(key) => Some(key.clone()),
                EmbeddedType::Written(_) => None,
            }));
        }
        found
    }
}

/// Unexported methods can only be implemented in the package that names them.
pub(crate) fn satisfies(
    methods: &BTreeSet<Method>,
    contract: &BTreeSet<Method>,
    same_package: bool,
) -> bool {
    contract
        .iter()
        .all(|method| methods.contains(method) && (same_package || method.is_exported()))
}

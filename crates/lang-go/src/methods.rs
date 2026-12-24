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
    /// The package that declares an unexported method. `node()` of one package is
    /// not `node()` of another, wherever the interface that asks for it is.
    pub(crate) declared_in: Option<String>,
}

impl Method {
    pub(crate) fn declared_in(&self, package: &str) -> Self {
        let is_exported = self.name.starts_with(char::is_uppercase);
        Self {
            declared_in: (!is_exported).then(|| package.to_string()),
            ..self.clone()
        }
    }
}

/// What a type declaration contributes to its method set.
#[derive(Clone, Debug, Default)]
pub(crate) struct TypeShape {
    pub(crate) methods: BTreeSet<Method>,
    pub(crate) embedded: Vec<EmbeddedType>,
    /// Whether it embeds a type of a library, whose methods the source does not
    /// show.
    pub(crate) embeds_library: bool,
    /// `~int | string` in an interface. Only type parameters can use it.
    pub(crate) has_type_set: bool,
}

#[derive(Clone, Debug)]
pub(crate) enum EmbeddedType {
    /// As written in the source.
    Written(TypeRef),
    /// A type of this project.
    Project(TypeKey),
}

/// A method by name, number of parameters, and number of results.
type KnownMethod = (&'static str, usize, usize);

/// The types of `sync` that a struct embeds to lock itself or to wait, with
/// their methods. Such a struct is common, and it gets no other method from
/// them.
const SYNC_TYPES: &[(&str, &[KnownMethod])] = &[
    (
        "Mutex",
        &[("Lock", 0, 0), ("TryLock", 0, 1), ("Unlock", 0, 0)],
    ),
    (
        "RWMutex",
        &[
            ("Lock", 0, 0),
            ("RLock", 0, 0),
            ("RLocker", 0, 1),
            ("RUnlock", 0, 0),
            ("TryLock", 0, 1),
            ("TryRLock", 0, 1),
            ("Unlock", 0, 0),
        ],
    ),
    ("Once", &[("Do", 1, 0)]),
    (
        "WaitGroup",
        &[("Add", 1, 0), ("Done", 0, 0), ("Go", 1, 0), ("Wait", 0, 0)],
    ),
];

/// The methods of a library type, for the few types whose methods are known.
pub(crate) fn library_methods(import_path: &str, name: &str) -> Option<Vec<Method>> {
    if import_path != "sync" {
        return None;
    }
    let (_, methods) = SYNC_TYPES.iter().find(|(known, _)| *known == name)?;
    let method = |&(name, parameters, results): &KnownMethod| Method {
        name: name.to_string(),
        parameters,
        results,
        declared_in: None,
    };
    Some(methods.iter().map(method).collect())
}

pub(crate) struct MethodSets<'a> {
    pub(crate) shapes: &'a HashMap<TypeKey, TypeShape>,
}

impl MethodSets<'_> {
    /// Own methods and those of embedded project types.
    pub(crate) fn of(&self, key: &TypeKey) -> BTreeSet<Method> {
        let shapes = self.with_embedded(key).into_iter();
        shapes
            .flat_map(|shape| shape.methods.iter().cloned())
            .collect()
    }

    /// Whether the type embeds a library type, by itself or through a project
    /// type. Such a type may have methods that the source does not show.
    pub(crate) fn embeds_library(&self, key: &TypeKey) -> bool {
        let shapes = self.with_embedded(key);
        shapes.iter().any(|shape| shape.embeds_library)
    }

    /// Whether an interface can only constrain type parameters.
    pub(crate) fn is_constraint(&self, key: &TypeKey) -> bool {
        let shapes = self.with_embedded(key);
        shapes.iter().any(|shape| shape.has_type_set)
    }

    /// The shape of a type and of the project types that it embeds.
    fn with_embedded(&self, key: &TypeKey) -> Vec<&TypeShape> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        let mut queue = vec![key.clone()];
        while let Some(key) = queue.pop() {
            let Some(shape) = self.shapes.get(&key).filter(|_| seen.insert(key)) else {
                continue;
            };
            found.push(shape);
            queue.extend(shape.embedded.iter().filter_map(|item| match item {
                EmbeddedType::Project(key) => Some(key.clone()),
                EmbeddedType::Written(_) => None,
            }));
        }
        found
    }
}

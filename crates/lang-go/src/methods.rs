//! Method sets, and which types satisfy which interfaces.

use crate::signatures::{Identities, Signature};
use crate::syntax::{TypeKey, TypeRef};
use std::collections::{BTreeSet, HashMap};

/// A method by name and arity, with type identities where a build proves them.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Method {
    pub(crate) name: String,
    pub(crate) parameters: usize,
    pub(crate) results: usize,
    pub(crate) signature: Signature,
    /// The package that declares an unexported method. `node()` of one package is
    /// not `node()` of another, wherever the interface that asks for it is.
    pub(crate) declared_in: Option<String>,
}

impl Method {
    pub(crate) fn read(node: tree_sitter::Node<'_>, source: &str) -> Option<Self> {
        use crate::syntax::{field_text, parameter_count, result_count};
        Some(Self {
            name: field_text(node, "name", source)?,
            parameters: parameter_count(node.child_by_field_name("parameters")?),
            results: result_count(node),
            signature: Signature::read(node, source),
            declared_in: None,
        })
    }

    pub(crate) fn declared_in(&self, package: &str) -> Self {
        let mut method = self.clone();
        let is_exported = self.name.starts_with(char::is_uppercase);
        method.declared_in = (!is_exported).then(|| package.to_string());
        method
    }

    pub(crate) fn fits(&self, other: &Self, types: Option<&Identities>) -> bool {
        self.name == other.name
            && self.declared_in == other.declared_in
            && self.parameters == other.parameters
            && self.results == other.results
            && self.signature.compatible(&other.signature, types)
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
        signature: Signature::default(),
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
        let mut methods = BTreeSet::new();
        let mut levels = HashMap::new();
        for (shape, level) in self.with_embedded(key) {
            let visible = shape.methods.iter().filter(|method| {
                let key = (
                    &method.name,
                    &method.declared_in,
                    method.parameters,
                    method.results,
                );
                *levels.entry(key).or_insert(level) == level
            });
            methods.extend(visible.cloned());
        }
        methods
    }

    /// Whether the type embeds a library type, by itself or through a project
    /// type. Such a type may have methods that the source does not show.
    pub(crate) fn embeds_library(&self, key: &TypeKey) -> bool {
        let shapes = self.with_embedded(key);
        shapes.iter().any(|(shape, _)| shape.embeds_library)
    }

    /// Whether an interface can only constrain type parameters.
    pub(crate) fn is_constraint(&self, key: &TypeKey) -> bool {
        let shapes = self.with_embedded(key);
        shapes.iter().any(|(shape, _)| shape.has_type_set)
    }

    /// The shape of a type and of the project types that it embeds.
    fn with_embedded(&self, key: &TypeKey) -> Vec<(&TypeShape, usize)> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        let mut queue = std::collections::VecDeque::from([(key.clone(), 0)]);
        while let Some((key, level)) = queue.pop_front() {
            let Some(shape) = self.shapes.get(&key).filter(|_| seen.insert(key)) else {
                continue;
            };
            found.push((shape, level));
            queue.extend(shape.embedded.iter().filter_map(|item| match item {
                EmbeddedType::Project(key) => Some((key.clone(), level + 1)),
                EmbeddedType::Written(_) => None,
            }));
        }
        found
    }
}

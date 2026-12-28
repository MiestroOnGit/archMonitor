//! The types of a project by their short names, with their methods and fields.

use super::declared::{Overrides, TypeDeclaration, TypeKind};
use std::collections::{HashMap, HashSet};

/// What an expression gives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Ty {
    /// A type of the project.
    Project(String),
    /// A type that is not in the project.
    Outside,
    /// The same, but it may pass calls on to a type of the project in it.
    Wrapper,
    #[default]
    Unknown,
}

#[derive(Default)]
pub(super) struct Types {
    known: HashMap<String, Type>,
    /// Names that may stand for any type.
    unclear: HashSet<String>,
}

#[derive(Default)]
struct Type {
    supertypes: Vec<String>,
    /// The types above it and those below it, however far.
    above: Vec<String>,
    below: Vec<String>,
    /// Whether one above it is not in the project.
    has_outside: bool,
    methods: HashMap<String, Vec<usize>>,
    prototypes: HashMap<String, Vec<Prototype>>,
    fields: HashMap<String, Ty>,
}

/// A method whose code is elsewhere, or that has none.
pub(super) struct Prototype {
    pub(super) returns: Ty,
    pub(super) overrides: Overrides,
    pub(super) is_entry_point: bool,
}

/// What a method may override.
#[derive(Default)]
pub(super) struct Overridden {
    pub(super) methods: Vec<usize>,
    pub(super) has_prototype: bool,
    /// Whether a type above is not in the project.
    pub(super) has_outside: bool,
}

impl Types {
    pub(super) fn add(&mut self, ty: TypeDeclaration) {
        if ty.kind != TypeKind::Class {
            self.unclear.insert(ty.name.clone());
        }
        if ty.kind != TypeKind::Alias {
            let known = self.known.entry(ty.name).or_default();
            known.supertypes.extend(ty.supertypes);
        }
    }

    pub(super) fn add_unclear(&mut self, names: impl IntoIterator<Item = String>) {
        self.unclear.extend(names);
    }

    /// Find what is above and below each type.
    pub(super) fn link(&mut self) {
        let names: Vec<String> = self.known.keys().cloned().collect();
        for name in names {
            let (above, has_outside) = self.lineage(&name);
            for ty in &above {
                let ty = self.known.get_mut(ty).expect("it is a known type");
                ty.below.push(name.clone());
            }
            let ty = self.known.get_mut(&name).expect("it is a known type");
            ty.above = above;
            ty.has_outside = has_outside;
        }
    }

    fn lineage(&self, name: &str) -> (Vec<String>, bool) {
        let mut above = Vec::new();
        let mut seen = HashSet::from([name]);
        let mut waiting = vec![name];
        let mut has_outside = false;
        while let Some(name) = waiting.pop() {
            let supertypes = self.known.get(name).map(|ty| &ty.supertypes);
            let supertypes = supertypes.into_iter().flatten();
            let (known, outside): (Vec<_>, Vec<_>) =
                supertypes.partition(|name| self.known.contains_key(*name));
            has_outside |= !outside.is_empty();
            for supertype in known.into_iter().filter(|name| seen.insert(name)) {
                above.push(supertype.clone());
                waiting.push(supertype);
            }
        }
        (above, has_outside)
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.known.contains_key(name)
    }

    pub(super) fn is_unclear(&self, name: &str) -> bool {
        self.unclear.contains(name)
    }

    /// The type of the project with this name.
    pub(super) fn named(&self, name: &str) -> Ty {
        if self.has(name) && !self.is_unclear(name) {
            Ty::Project(name.to_string())
        } else {
            Ty::Unknown
        }
    }

    pub(super) fn add_method(&mut self, owner: &str, name: String, number: usize) {
        let ty = self.known.entry(owner.to_string()).or_default();
        ty.methods.entry(name).or_default().push(number);
    }

    pub(super) fn add_prototype(&mut self, owner: &str, name: String, prototype: Prototype) {
        let ty = self.known.entry(owner.to_string()).or_default();
        ty.prototypes.entry(name).or_default().push(prototype);
    }

    /// What the type says about a method whose code is elsewhere.
    pub(super) fn prototypes(&self, owner: &str, name: &str) -> &[Prototype] {
        let ty = self.known.get(owner);
        let prototypes = ty.and_then(|ty| ty.prototypes.get(name));
        prototypes.map_or(&[], Vec::as_slice)
    }

    pub(super) fn add_field(&mut self, owner: &str, name: &str, ty: Ty) {
        let Some(owner) = self.known.get_mut(owner) else {
            return;
        };
        let known = owner.fields.entry(name.to_string());
        let known = known.or_insert_with(|| ty.clone());
        if *known != ty {
            *known = Ty::Unknown;
        }
    }

    /// The type and those above it.
    fn from(&self, name: &str) -> impl Iterator<Item = &Type> {
        let own = self.known.get(name);
        let above = own.into_iter().flat_map(|ty| &ty.above);
        own.into_iter()
            .chain(above.filter_map(|name| self.known.get(name)))
    }

    pub(super) fn field(&self, owner: &str, name: &str) -> Option<Ty> {
        self.from(owner).find_map(|ty| ty.fields.get(name)).cloned()
    }

    /// The methods that a call on a value of this type may reach, with what those return
    /// that are elsewhere.
    pub(super) fn methods(&self, owner: &str, name: &str) -> (Vec<usize>, Vec<&Ty>) {
        let mut methods = Vec::new();
        let mut elsewhere = Vec::new();
        for ty in self.from(owner) {
            let own = ty.methods.get(name);
            methods.extend(own.into_iter().flatten().copied());
            let Some(prototypes) = ty.prototypes.get(name) else {
                continue;
            };
            elsewhere.extend(prototypes.iter().map(|it| &it.returns));
            if own.is_none() {
                let below = ty.below.iter().filter_map(|name| self.known.get(name));
                let below = below.filter_map(|ty| ty.methods.get(name));
                methods.extend(below.flatten().copied());
            }
        }
        (methods, elsewhere)
    }

    /// The methods with this name in the types above the owner.
    pub(super) fn overridden(&self, owner: &str, name: &str) -> Overridden {
        let mut found = Overridden::default();
        for ty in self.from(owner).skip(1) {
            found
                .methods
                .extend(ty.methods.get(name).into_iter().flatten());
            found.has_prototype |= ty.prototypes.contains_key(name);
        }
        found.has_outside = self.known.get(owner).is_some_and(|ty| ty.has_outside);
        found
    }
}

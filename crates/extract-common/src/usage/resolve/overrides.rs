//! Which methods stand for one of a supertype.

use super::Project;
use crate::usage::declared::Overrides;
use archmonitor_plugin_api::FunctionDeclaration;

/// What the types above a method mean for it.
#[derive(Default)]
struct Above {
    methods: Vec<usize>,
    is_entry_point: bool,
    fits_outside_types: bool,
}

impl Above {
    /// `is_open` says whether one of the types may be outside the project and have it.
    fn new(methods: Vec<usize>, is_open: bool) -> Self {
        Self {
            methods,
            is_entry_point: is_open,
            fits_outside_types: is_open,
        }
    }
}

impl Project {
    /// Tell each method which others it overrides, and find those that code outside the
    /// project may call through a supertype.
    pub(super) fn link(mut self) -> Vec<FunctionDeclaration> {
        for number in 0..self.declarations.len() {
            let name = &self.declarations[number].name;
            let owner = self.member_of[number].as_deref();
            let prototypes = owner.map(|owner| self.types.prototypes(owner, name));
            let prototypes = prototypes.unwrap_or_default();
            let is_entry_point = prototypes.iter().any(|it| it.is_entry_point);
            let announced = prototypes.iter().map(|it| &it.overrides);
            // The code in a source file does not repeat what the header says.
            let announced = announced.max_by_key(|it| **it == Overrides::Yes);
            let own = &self.overrides[number];
            let overrides = announced.filter(|_| *own == Overrides::Unknown);

            let above = self.above(overrides.unwrap_or(own), owner, name);
            let declaration = &mut self.declarations[number];
            let methods = above.methods.into_iter();
            declaration.overrides = methods.filter(|it| *it != number).collect();
            declaration.is_entry_point |= is_entry_point || above.is_entry_point;
            declaration.fits_outside_types |= above.fits_outside_types;
        }
        self.declarations
    }

    fn above(&self, overrides: &Overrides, owner: Option<&str>, name: &str) -> Above {
        match (overrides, owner) {
            (Overrides::In(ty), _) => {
                let (methods, elsewhere) = self.types.methods(ty, name);
                let is_known = !(methods.is_empty() && elsewhere.is_empty());
                Above::new(methods, !is_known)
            }
            (Overrides::Yes, Some(owner)) => {
                let above = self.types.overridden(owner, name);
                let is_known = above.has_prototype || !above.methods.is_empty();
                Above {
                    fits_outside_types: above.has_outside,
                    ..Above::new(above.methods, !is_known)
                }
            }
            (Overrides::Unknown, Some(owner)) => {
                let above = self.types.overridden(owner, name);
                Above::new(above.methods, above.has_outside)
            }
            (Overrides::Yes, None) => Above::new(Vec::new(), true),
            (Overrides::No, _) | (Overrides::Unknown, None) => Above::default(),
        }
    }
}

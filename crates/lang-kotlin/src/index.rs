//! Types and packages of the project's Kotlin files, by name.

use crate::collect::PendingFile;
use crate::syntax::qualify;
use archmonitor_plugin_api::{LanguageFacts, TypeFact, TypeId};
use std::collections::{HashMap, HashSet};

pub(crate) struct TypeIndex {
    types: HashMap<String, TypeFact>,
    /// Packages that hold files.
    packages: HashSet<String>,
    /// Top-level functions and properties.
    members: HashSet<String>,
}

impl TypeIndex {
    /// `joined` holds `actual` declarations, which their `expect` one stands for.
    pub(crate) fn new(
        facts: &LanguageFacts,
        files: &[PendingFile],
        joined: &HashSet<TypeId>,
    ) -> Self {
        let members = files.iter().flat_map(|file| {
            let names = file.top_level.iter();
            names.map(|name| qualify(&file.package, name))
        });
        Self {
            members: members.collect(),
            types: facts
                .types
                .iter()
                .filter(|ty| !joined.contains(&ty.id))
                .map(|ty| (ty.qualified_name.clone(), ty.clone()))
                .collect(),
            packages: facts
                .packages
                .iter()
                .filter(|package| !package.files.is_empty())
                .map(|package| package.name.clone())
                .collect(),
        }
    }

    /// The package and member that a dotted name starts with. A package of one
    /// part, as in `store.open()`, may as well be a variable.
    pub(crate) fn top_level_member<'a>(&self, name: &'a str) -> Option<(&'a str, &'a str)> {
        let mut candidate = name;
        while let Some((package, member)) = candidate.rsplit_once('.') {
            if package.contains('.') && self.members.contains(candidate) {
                return Some((package, member));
            }
            candidate = package;
        }
        None
    }

    pub(crate) fn get(&self, qualified: &str) -> Option<&TypeFact> {
        self.types.get(qualified)
    }

    pub(crate) fn has_package(&self, name: &str) -> bool {
        self.packages.contains(name)
    }

    /// The project type named by the longest leading part of a dotted name.
    pub(crate) fn longest_prefix(&self, name: &str) -> Option<&TypeFact> {
        let mut candidate = name;
        while candidate.contains('.') {
            if let Some(ty) = self.get(candidate) {
                return Some(ty);
            }
            candidate = candidate.rsplit_once('.')?.0;
        }
        None
    }

    /// Whether a name starts like the packages of this project. One shared part,
    /// such as `com`, says nothing.
    pub(crate) fn looks_like_project(&self, name: &str) -> bool {
        let root = |name: &str| {
            let mut parts = name.split('.');
            Some((parts.next()?.to_string(), parts.next()?.to_string()))
        };
        let wanted = root(name);
        wanted.is_some() && self.packages.iter().any(|package| root(package) == wanted)
    }
}

//! Types and packages of the project's Kotlin files, by name.

use archmonitor_plugin_api::{LanguageFacts, TypeFact};
use std::collections::{HashMap, HashSet};

pub(crate) struct TypeIndex {
    types: HashMap<String, TypeFact>,
    /// Packages that hold files.
    packages: HashSet<String>,
}

impl TypeIndex {
    pub(crate) fn new(facts: &LanguageFacts) -> Self {
        Self {
            types: facts
                .types
                .iter()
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

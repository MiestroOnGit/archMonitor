//! Types and packages of the project's Kotlin files, by name.

use crate::collect::PendingFile;
use crate::syntax::qualify;
use crate::types::Supertype;
use archmonitor_plugin_api::{LanguageFacts, Site, SourceLinks, TypeFact, TypeId};
use std::collections::{HashMap, HashSet};

pub(crate) struct TypeIndex<'a> {
    types: Vec<TypeFact>,
    by_name: HashMap<String, Vec<usize>>,
    declarations: HashMap<Site, usize>,
    links: Option<&'a dyn SourceLinks>,
    /// Packages that hold files.
    packages: HashSet<String>,
    /// Top-level functions and properties.
    members: HashSet<String>,
}

impl<'a> TypeIndex<'a> {
    /// `joined` holds `actual` declarations, which their `expect` one stands for.
    pub(crate) fn new(
        facts: &LanguageFacts,
        files: &mut [PendingFile],
        joined: &HashSet<TypeId>,
        links: Option<&'a dyn SourceLinks>,
    ) -> Self {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, ty) in facts.types.iter().enumerate() {
            if !joined.contains(&ty.id) {
                by_name
                    .entry(ty.qualified_name.clone())
                    .or_default()
                    .push(at);
            }
        }
        let declarations = files
            .iter_mut()
            .flat_map(|file| file.declarations.drain(..))
            .filter(|(_, at)| !joined.contains(&facts.types[*at].id))
            .collect();
        let members = files.iter().flat_map(|file| {
            let names = file.top_level.iter();
            names.map(|name| qualify(&file.package, name))
        });
        Self {
            members: members.collect(),
            types: facts.types.clone(),
            by_name,
            declarations,
            links,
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
    pub(crate) fn top_level_member<'s>(&self, name: &'s str) -> Option<(&'s str, &'s str)> {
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
        // Keep the source-only choice when an index cannot select a copy.
        self.types.get(*self.by_name.get(qualified)?.last()?)
    }

    fn declaration(&self, site: &Site) -> Option<&TypeFact> {
        self.types.get(*self.declarations.get(site)?)
    }

    fn definition(&self, site: Option<&Site>) -> Option<&TypeFact> {
        self.declaration(&self.links?.definition(site?)?)
    }

    fn has_copies(&self, ty: &TypeFact) -> bool {
        self.by_name
            .get(&ty.qualified_name)
            .is_some_and(|found| found.len() > 1)
    }

    pub(crate) fn imported_copy(&self, ty: &TypeFact, site: Option<&Site>) -> Option<&TypeFact> {
        if !self.has_copies(ty) {
            return None;
        }
        self.definition(site).filter(|other| {
            other.qualified_name == ty.qualified_name && other.package_id == ty.package_id
        })
    }

    pub(crate) fn parent(
        &self,
        parent: &Supertype,
        names: &[String],
        own: Option<&TypeFact>,
    ) -> Option<&TypeFact> {
        if own.is_some_and(|ty| !self.has_copies(ty)) {
            return None;
        }
        let candidate = |ty: &&TypeFact| {
            ty.id != parent.implementor
                && own.map_or_else(
                    || names.contains(&ty.qualified_name),
                    |source| {
                        ty.qualified_name == source.qualified_name
                            && ty.package_id == source.package_id
                    },
                )
        };
        if let Some(ty) = self.definition(parent.site.as_ref()).filter(candidate) {
            return Some(ty);
        }
        let site = parent.declaration.as_ref()?;
        if self.declaration(site)?.id != parent.implementor {
            return None;
        }
        let targets = self.links?.implementation_targets(site);
        let mut matching = targets
            .iter()
            .filter_map(|site| self.declaration(site))
            .filter(candidate);
        let first = matching.next()?;
        matching.all(|ty| ty.id == first.id).then_some(first)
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

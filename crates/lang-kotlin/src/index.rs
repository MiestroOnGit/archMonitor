//! Types and packages of the project's Kotlin files, by name.

use crate::aliases::AliasLinks;
use crate::collect::PendingFile;
use crate::syntax::qualify;
use crate::types::Supertype;
use archmonitor_plugin_api::{
    LanguageFacts, LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks, TypeFact, TypeId,
};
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
    aliases: HashSet<String>,
    member_sites: HashMap<Site, String>,
    expanded: HashMap<(String, Site), Option<std::path::PathBuf>>,
}

impl<'a> TypeIndex<'a> {
    /// `joined` holds `actual` declarations, which their `expect` one stands for.
    pub(crate) fn new(
        facts: &LanguageFacts,
        files: &mut [PendingFile],
        joined: &HashSet<TypeId>,
        links: Option<&'a dyn SourceLinks>,
        aliases: Option<&AliasLinks>,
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
            names.map(|(name, site)| (site.clone(), qualify(&file.package, name)))
        });
        let member_sites: HashMap<_, _> = members.collect();
        // scip-java can expand an imported alias to its target. Match its
        // declaration only when both the import and the RHS identify that type.
        let mut expanded = HashMap::new();
        for (site, name) in &member_sites {
            if let Some(target) = aliases.and_then(|aliases| aliases.expanded(site)) {
                expanded
                    .entry((name.clone(), target.clone()))
                    .and_modify(|file| *file = None)
                    .or_insert_with(|| Some(site.file.clone()));
            }
        }
        let aliases = files
            .iter()
            .flat_map(|file| {
                file.type_aliases
                    .iter()
                    .map(|(name, _)| qualify(&file.package, name))
            })
            .collect();
        Self {
            aliases,
            expanded,
            members: member_sites.values().cloned().collect(),
            member_sites,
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
    pub(crate) fn top_level_member<'s>(
        &self,
        name: &'s str,
        sites: &[Site],
    ) -> Option<(&'s str, &'s str, Option<std::path::PathBuf>)> {
        let mut candidate = name;
        while let Some((package, member)) = candidate.rsplit_once('.') {
            let path = candidate;
            candidate = package;
            if !package.contains('.') || !self.members.contains(path) {
                continue;
            }
            let file = self.member_file(path, sites);
            // Source-only lookup recognizes functions and properties here.
            // A qualified type alias needs evidence of its declaration.
            if file.is_some() || !self.aliases.contains(path) {
                return Some((package, member, file));
            }
        }
        None
    }

    pub(crate) fn has_member(&self, name: &str) -> bool {
        self.members.contains(name)
    }

    pub(crate) fn member_file(&self, name: &str, sites: &[Site]) -> Option<std::path::PathBuf> {
        if !self.members.contains(name) {
            return None;
        }
        let site = sites.get(name.matches('.').count())?;
        let links = self.links?;
        let target = links.reference(site, LinkUse::Import, true)?;
        if self
            .member_sites
            .get(&target)
            .is_some_and(|declared| declared == name)
        {
            Some(target.file)
        } else if let Some(Some(file)) = self.expanded.get(&(name.to_string(), target)) {
            Some(file.clone())
        } else {
            links.finish(
                LinkRequest::new(site, LinkUse::Import, LinkQuestion::Definition, true),
                false,
            );
            None
        }
    }

    pub(crate) fn get(&self, qualified: &str) -> Option<&TypeFact> {
        // Keep the source-only choice when an index cannot select a copy.
        self.types.get(*self.by_name.get(qualified)?.last()?)
    }

    fn declaration(&self, site: &Site) -> Option<&TypeFact> {
        self.types.get(*self.declarations.get(site)?)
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
        let site = site?;
        let links = self.links?;
        let target = links.reference(site, LinkUse::Import, true)?;
        let found = self.declaration(&target).filter(|other| {
            other.qualified_name == ty.qualified_name && other.package_id == ty.package_id
        });
        if found.is_none() {
            links.finish(
                LinkRequest::new(site, LinkUse::Import, LinkQuestion::Definition, true),
                false,
            );
        }
        found
    }

    pub(crate) fn parent(
        &self,
        parent: &Supertype,
        target: Option<&Site>,
        names: &[String],
        stars: &[String],
        own: Option<&TypeFact>,
        alias_copies: bool,
    ) -> Option<&TypeFact> {
        let star = own.is_some_and(|ty| stars.contains(&ty.qualified_name));
        if !star && !alias_copies && own.is_some_and(|ty| !self.has_copies(ty)) {
            return None;
        }
        let candidate = |ty: &&TypeFact| {
            ty.id != parent.implementor
                && own.map_or_else(
                    || names.contains(&ty.qualified_name),
                    |source| {
                        (ty.qualified_name == source.qualified_name
                            && ty.package_id == source.package_id)
                            || star && stars.contains(&ty.qualified_name)
                    },
                )
        };
        if let Some(ty) = target
            .and_then(|site| self.declaration(site))
            .filter(candidate)
        {
            return Some(ty);
        }
        let links = self.links?;
        let found = parent.declaration.as_ref().and_then(|site| {
            if self.declaration(site)?.id != parent.implementor {
                return None;
            }
            let targets = links.implementation_targets(site);
            let mut matching = targets
                .iter()
                .filter_map(|site| self.declaration(site))
                .filter(candidate);
            let first = matching.next()?;
            matching.all(|ty| ty.id == first.id).then_some(first)
        });
        let alternatives = star
            && stars.iter().any(|name| {
                own.is_some_and(|ty| ty.qualified_name != *name) && self.get(name).is_some()
            });
        // Mark the original lookup local only when the declaration and the
        // implementation relationship both fail to disambiguate it.
        if found.is_none()
            && (alias_copies || own.is_some_and(|ty| self.has_copies(ty)) || alternatives)
        {
            let request = LinkRequest::new(
                parent.site.as_ref()?,
                LinkUse::Type,
                LinkQuestion::Definition,
                true,
            );
            links.finish(request, false);
        }
        found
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

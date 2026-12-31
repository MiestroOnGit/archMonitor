use crate::syntax::is_jdk_or_external_prefix;
use archmonitor_plugin_api::{
    LanguageFacts, LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks, TypeFact,
};
use extract_common::TypeLookup;
use std::collections::{HashMap, HashSet};

pub(crate) struct TypeIndex<'a> {
    pub(crate) types: Vec<TypeFact>,
    declarations: HashMap<Site, usize>,
    pub(crate) links: Option<&'a dyn SourceLinks>,
    by_qualified: HashMap<String, Vec<usize>>,
    pub(crate) packages: HashSet<String>,
    /// Packages that hold types, unlike `com` above `com.example`.
    declared: HashSet<String>,
}

impl<'a> TypeIndex<'a> {
    pub(crate) fn new(
        facts: &LanguageFacts,
        declarations: HashMap<Site, usize>,
        links: Option<&'a dyn SourceLinks>,
    ) -> Self {
        let mut by_qualified: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, ty) in facts.types.iter().enumerate() {
            by_qualified
                .entry(ty.qualified_name.clone())
                .or_default()
                .push(idx);
        }
        let packages = facts
            .packages
            .iter()
            .map(|package| package.name.clone())
            .collect();
        let declared = facts
            .packages
            .iter()
            .filter(|package| !package.files.is_empty())
            .map(|package| package.name.clone())
            .collect();
        Self {
            types: facts.types.clone(),
            by_qualified,
            declarations,
            links,
            packages,
            declared,
        }
    }

    pub(crate) fn declaration(&self, site: &Site) -> Option<&TypeFact> {
        self.types.get(*self.declarations.get(site)?)
    }

    pub(crate) fn definition(&self, site: &Site) -> Option<&TypeFact> {
        self.declaration(&self.links?.definition(site)?)
    }

    /// A duplicate source set can change the file but never the import route.
    pub(crate) fn indexed_copy(&self, ty: &TypeFact, sites: &[Site]) -> Option<&TypeFact> {
        if self.by_qualified.get(&ty.qualified_name)?.len() < 2 {
            return None;
        }
        let links = self.links?;
        let site = sites.get(ty.qualified_name.matches('.').count())?;
        let target = links.reference(site, LinkUse::Import, true)?;
        let found = self.declaration(&target).filter(|candidate| {
            candidate.package_id == ty.package_id && candidate.qualified_name == ty.qualified_name
        });
        if found.is_none() {
            links.finish(
                LinkRequest::new(site, LinkUse::Import, LinkQuestion::Definition, true),
                false,
            );
        }
        found
    }

    pub(crate) fn parents(&self, implementor: &Site) -> Vec<&TypeFact> {
        self.links
            .into_iter()
            .flat_map(|links| links.implementation_targets(implementor))
            .filter_map(|target| self.declaration(&target))
            .collect()
    }

    /// The copies of the type with this name: several when two source trees
    /// declare it. A name that several packages declare gives none.
    pub(crate) fn copies(&self, name: &str) -> Vec<&TypeFact> {
        let found = self.by_qualified.get(name).into_iter().flatten();
        let found: Vec<&TypeFact> = found.map(|idx| &self.types[*idx]).collect();
        if TypeLookup::share_a_package(&found) {
            found
        } else {
            Vec::new()
        }
    }

    /// The project type named by the longest leading part of a dotted name.
    /// At least one dot must remain, because a bare name says nothing about
    /// its package.
    pub(crate) fn longest_qualified_prefix(&self, name: &str) -> Option<&TypeFact> {
        let mut candidate = name;
        while candidate.contains('.') {
            // Two source trees may declare the same type. Either one gives the
            // package, which is all that a dependency needs.
            if let Some(first) = self.by_qualified.get(candidate).and_then(|all| all.first()) {
                return Some(&self.types[*first]);
            }
            candidate = candidate.rsplit_once('.')?.0;
        }
        None
    }

    pub(crate) fn types_in_package(&self, package: &str, simple: &str) -> Vec<&TypeFact> {
        self.types
            .iter()
            .filter(|ty| {
                ty.name == simple && ty.parent_type.is_none() && package_of_type(ty) == package
            })
            .collect()
    }
}

pub(crate) fn is_external_import(path: &str, index: &TypeIndex) -> bool {
    if is_jdk_or_external_prefix(path) {
        return true;
    }
    !is_project_looking(path, index)
}

fn is_project_looking(path: &str, index: &TypeIndex) -> bool {
    if index.declared.iter().any(|package| {
        !package.is_empty()
            && (path == package
                || path.starts_with(&format!("{package}."))
                || package.starts_with(&format!("{path}.")))
    }) {
        return true;
    }
    // One shared part, such as `com`, says nothing.
    let root = |name: &str| {
        let mut parts = name.split('.');
        Some((parts.next()?.to_string(), parts.next()?.to_string()))
    };
    let wanted = root(path);
    wanted.is_some() && index.declared.iter().any(|package| root(package) == wanted)
}

pub(crate) fn package_of_type(ty: &TypeFact) -> &str {
    ty.package_id
        .as_str()
        .strip_prefix("java:")
        .unwrap_or(ty.package_id.as_str())
}

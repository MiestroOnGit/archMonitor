use crate::arity::{metadata_name, WantedType};
use crate::syntax::is_bcl_or_external_prefix;
use archmonitor_plugin_api::{
    LanguageFacts, LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks, TypeFact,
};
use std::collections::{HashMap, HashSet};

pub(crate) struct TypeIndex {
    types: Vec<TypeFact>,
    by_qualified: HashMap<String, Vec<usize>>,
    by_name: HashMap<String, Vec<usize>>,
    pub(crate) packages: HashSet<String>,
}

impl TypeIndex {
    pub(crate) fn new(facts: &LanguageFacts) -> Self {
        let mut by_qualified: HashMap<String, Vec<usize>> = HashMap::new();
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, ty) in facts.types.iter().enumerate() {
            by_qualified
                .entry(ty.qualified_name.clone())
                .or_default()
                .push(idx);
            by_name.entry(ty.name.clone()).or_default().push(idx);
        }
        let packages = facts
            .packages
            .iter()
            .map(|package| package.name.clone())
            .collect();
        Self {
            types: facts.types.clone(),
            by_qualified,
            by_name,
            packages,
        }
    }

    /// The type with this name. `Option` and `Option<T>` share theirs, and either
    /// one gives the package, which is all that a dependency needs.
    pub(crate) fn qualified(&self, name: &str) -> Option<&TypeFact> {
        let first = self.by_qualified.get(name)?.first()?;
        Some(&self.types[*first])
    }

    pub(crate) fn ambiguous(&self, name: &str) -> bool {
        self.by_qualified.get(name).is_some_and(|all| all.len() > 1)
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
        let named = self.by_name.get(simple).into_iter().flatten();
        named
            .map(|idx| &self.types[*idx])
            .filter(|ty| ty.parent_type.is_none() && package_of_type(ty) == package)
            .collect()
    }
}

pub(crate) fn is_external_import(path: &str, index: &TypeIndex) -> bool {
    if is_bcl_or_external_prefix(path) {
        return true;
    }
    !is_project_looking(path, index)
}

fn is_project_looking(path: &str, index: &TypeIndex) -> bool {
    if index.packages.iter().any(|package| {
        !package.is_empty()
            && (path == package
                || path.starts_with(&format!("{package}."))
                || package.starts_with(&format!("{path}.")))
    }) {
        return true;
    }
    let import_root = path.split('.').next().unwrap_or(path);
    index.packages.iter().any(|package| {
        package
            .split('.')
            .next()
            .is_some_and(|root| !root.is_empty() && root == import_root)
    })
}

pub(crate) fn package_of_type(ty: &TypeFact) -> &str {
    ty.package_id
        .as_str()
        .strip_prefix("csharp:")
        .unwrap_or(ty.package_id.as_str())
}

/// Every part of a partial declaration names the same canonical type.
pub(crate) struct TypeSites<'a> {
    names: &'a HashMap<Site, String>,
    multipart: HashSet<&'a str>,
    types: HashMap<&'a str, &'a TypeFact>,
    links: Option<&'a dyn SourceLinks>,
}

impl<'a> TypeSites<'a> {
    pub(crate) fn new(
        names: &'a HashMap<Site, String>,
        types: &'a [TypeFact],
        links: Option<&'a dyn SourceLinks>,
    ) -> Self {
        let mut seen = HashSet::new();
        let multipart = names
            .values()
            .map(String::as_str)
            .filter(|name| !seen.insert(*name))
            .collect();
        let types = types.iter().map(|ty| (metadata_name(ty), ty)).collect();
        Self {
            names,
            multipart,
            types,
            links,
        }
    }

    pub(crate) fn declaration(&self, site: &Site) -> Option<&'a TypeFact> {
        self.types.get(self.names.get(site)?.as_str()).copied()
    }

    pub(crate) fn indexed(&self) -> bool {
        self.links.is_some()
    }

    pub(crate) fn several_files(&self, ty: &TypeFact) -> bool {
        self.multipart.contains(metadata_name(ty))
    }

    /// A partial declaration can have several sites but only one type.
    pub(crate) fn referenced(
        &self,
        site: &Site,
        consumer: LinkUse,
        local: bool,
        wanted: WantedType<'_>,
    ) -> Option<&'a TypeFact> {
        let links = self.links?;
        let targets = links.parts(site, consumer, local);
        if targets.is_empty() {
            return None;
        }
        let found = self.select(&targets, wanted);
        if found.is_none() {
            self.reject(site, consumer, local);
        }
        found
    }

    /// Some indexers use a single symbol for Tools and Tools<T>. Never
    /// disambiguate unrelated types just because one has the right arity.
    fn select(&self, targets: &[Site], wanted: WantedType<'_>) -> Option<&'a TypeFact> {
        let family = &self.declaration(targets.first()?)?.qualified_name;
        let mut found: Option<&TypeFact> = None;
        for site in targets {
            let ty = self.declaration(site)?;
            if &ty.qualified_name != family {
                return None;
            }
            if !wanted.matches(ty) {
                continue;
            }
            if found.is_some_and(|first| first.id != ty.id) {
                return None;
            }
            found = Some(ty);
        }
        found
    }

    pub(crate) fn reject(&self, site: &Site, consumer: LinkUse, local: bool) {
        if let Some(links) = self.links {
            links.finish(
                LinkRequest::new(site, consumer, LinkQuestion::Declarations, local),
                false,
            );
        }
    }

    pub(crate) fn parent(
        &self,
        implementor: &Site,
        base: &Site,
        wanted: WantedType<'_>,
        local: bool,
    ) -> Option<&'a TypeFact> {
        let links = self.links?;
        let name = wanted.name.rsplit('.').next()?;
        if let Some(target) = self.referenced(base, LinkUse::Type, local, wanted) {
            if target.name == name {
                return Some(target);
            }
            self.reject(base, LinkUse::Type, local);
        }
        let targets = links.implementation_targets(implementor);
        let mut matches = targets
            .iter()
            .filter_map(|site| self.declaration(site))
            .filter(|ty| ty.name == name && wanted.matches(ty));
        let first = matches.next()?;
        matches.all(|other| other.id == first.id).then_some(first)
    }
}

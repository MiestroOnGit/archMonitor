use crate::arity::{metadata_name, WantedType};
use crate::imports::UsingDirective;
use archmonitor_plugin_api::{LanguageFacts, Site, SourceLinks, TypeFact};
use extract_common::TypeLookup;
use std::collections::HashMap;
use std::path::Path;

pub(crate) struct ImplWalker<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) package: String,
    pub(crate) usings: &'a [UsingDirective],
    pub(crate) types: &'a TypeLookup<'a>,
    pub(crate) originals: &'a TypeLookup<'a>,
    pub(crate) sites: &'a TypeSites<'a>,
    pub(crate) stack: Vec<TypeFact>,
    pub(crate) facts: &'a mut LanguageFacts,
}

/// Every part of a partial declaration names the same canonical type.
pub(crate) struct TypeSites<'a> {
    names: &'a HashMap<Site, String>,
    types: HashMap<&'a str, &'a TypeFact>,
    links: Option<&'a dyn SourceLinks>,
}

impl<'a> TypeSites<'a> {
    pub(crate) fn new(
        names: &'a HashMap<Site, String>,
        types: &'a [TypeFact],
        links: Option<&'a dyn SourceLinks>,
    ) -> Self {
        let types = types.iter().map(|ty| (metadata_name(ty), ty)).collect();
        Self {
            names,
            types,
            links,
        }
    }

    pub(crate) fn declaration(&self, site: &Site) -> Option<&'a TypeFact> {
        self.types.get(self.names.get(site)?.as_str()).copied()
    }

    pub(crate) fn parent(
        &self,
        implementor: &Site,
        base: &Site,
        wanted: WantedType<'_>,
    ) -> Option<&'a TypeFact> {
        let links = self.links?;
        if let Some(target) = links.definition(base) {
            return self.declaration(&target);
        }
        let targets = links.implementation_targets(implementor);
        let name = wanted.name.rsplit('.').next()?;
        let mut matches = targets
            .iter()
            .filter_map(|site| self.declaration(site))
            .filter(|ty| ty.name == name && wanted.matches(ty));
        let first = matches.next()?;
        matches.all(|other| other.id == first.id).then_some(first)
    }
}

//! TypeScript can emit several definition spans for a single interface. Only
//! declarations in the same scope, file and generic family may stand together.

use crate::pending::InterfaceShape;
use archmonitor_plugin_api::{
    LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks, TypeFact, TypeId,
};
use extract_common::DataTypes;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct Merged {
    canonical: HashMap<Site, Site>,
}

impl Merged {
    pub(super) fn collect(
        types: &[TypeFact],
        declarations: &[(Site, TypeId)],
        interfaces: &HashMap<TypeId, InterfaceShape>,
        data: &mut DataTypes,
    ) -> Self {
        if declarations.is_empty() {
            return Self::default();
        }
        let by_id: HashMap<_, _> = types.iter().map(|ty| (&ty.id, ty)).collect();
        let mut groups = HashMap::<_, Vec<Site>>::new();
        for (site, id) in declarations {
            let Some(shape) = interfaces.get(id) else {
                continue;
            };
            let ty = by_id[id];
            if !ty.nested_in_function {
                let key = (&ty.file, &ty.qualified_name, shape.arity);
                groups.entry(key).or_default().push(site.clone());
            }
        }
        let mut merged = Self::default();
        for sites in groups.into_values().filter(|group| group.len() > 1) {
            data.merge_parts(&sites);
            for site in &sites {
                merged.canonical.insert(site.clone(), sites[0].clone());
            }
        }
        merged
    }

    pub(super) fn links<'a>(
        &'a self,
        links: &'a dyn SourceLinks,
        consumer: LinkUse,
    ) -> impl SourceLinks + 'a {
        TypeLinks {
            merged: self,
            links,
            consumer,
        }
    }
}

struct TypeLinks<'a> {
    merged: &'a Merged,
    links: &'a dyn SourceLinks,
    consumer: LinkUse,
}

impl TypeLinks<'_> {
    fn target(&self, site: &Site, local: bool) -> Option<Site> {
        let sites = self.links.parts(site, self.consumer, local);
        let mut canonical = sites
            .iter()
            .map(|s| self.merged.canonical.get(s).unwrap_or(s));
        let first = canonical.next()?;
        if !canonical.all(|s| s == first) {
            self.rejected(site);
            return None;
        }
        Some(first.clone())
    }
}

impl SourceLinks for TypeLinks<'_> {
    fn definition(&self, site: &Site) -> Option<Site> {
        self.target(site, false)
    }
    fn project_definition(&self, site: &Site) -> Option<Site> {
        self.target(site, true)
    }
    fn rejected(&self, site: &Site) {
        self.links.finish(
            LinkRequest::new(site, self.consumer, LinkQuestion::Declarations, true),
            false,
        );
    }
    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        self.links.module_file(site)
    }
    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.links.implementation_targets(site)
    }
}

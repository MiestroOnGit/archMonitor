//! A type use can name an alias declaration instead of the class itself.
//! Import edges still refer to the file declaring the alias.

use crate::collect::PendingFile;
use archmonitor_plugin_api::{Site, SourceLinks};
use std::collections::HashMap;
use std::path::PathBuf;

pub(crate) struct AliasLinks<'a> {
    links: &'a dyn SourceLinks,
    targets: HashMap<Site, Site>,
}

impl<'a> AliasLinks<'a> {
    pub(crate) fn new(files: &[PendingFile], links: &'a dyn SourceLinks) -> Self {
        let targets: HashMap<_, _> = files
            .iter()
            .flat_map(|file| &file.alias_sites)
            .filter_map(|(alias, name)| Some((alias.clone(), links.definition(name)?)))
            .collect();
        let mut children: HashMap<Site, Vec<Site>> = HashMap::new();
        for (alias, target) in &targets {
            children
                .entry(target.clone())
                .or_default()
                .push(alias.clone());
        }
        // Traverse outward from terminals. A cycle has no terminal.
        let mut ready: Vec<_> = children
            .keys()
            .filter(|site| !targets.contains_key(*site))
            .map(|site| (site.clone(), site.clone()))
            .collect();
        let mut resolved = HashMap::new();
        while let Some((site, target)) = ready.pop() {
            for alias in children.remove(&site).into_iter().flatten() {
                resolved.insert(alias.clone(), target.clone());
                ready.push((alias, target.clone()));
            }
        }
        Self {
            links,
            targets: resolved,
        }
    }

    pub(crate) fn expanded(&self, alias: &Site) -> Option<&Site> {
        self.targets.get(alias)
    }
}

impl SourceLinks for AliasLinks<'_> {
    fn definition(&self, site: &Site) -> Option<Site> {
        let target = self.links.definition(site)?;
        Some(self.expanded(&target).cloned().unwrap_or(target))
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.links.implementation_targets(site)
    }

    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        self.links.module_file(site)
    }
}

//! A type use can name an alias declaration instead of the class itself.
//! Import edges still refer to the file declaring the alias.

use crate::collect::PendingFile;
use archmonitor_plugin_api::{Candidates, LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks};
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
            .filter_map(|(alias, name)| {
                links.local_alias(alias, name);
                Some((alias.clone(), links.definition(name)?))
            })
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

    /// Copies of a typealias may expand to different types. The final
    /// declaration must be verified at the use and at the alias itself.
    pub(crate) fn select<'b, 'c>(
        &self,
        copies: &'b [(&'c PendingFile, &'c str)],
        name: &str,
        target: &Site,
    ) -> Option<&'b (&'c PendingFile, &'c str)> {
        let short = name.rsplit('.').next()?;
        let mut matched = copies.iter().filter(|(file, _)| {
            file.top_level
                .iter()
                .any(|(local, site)| local == short && self.expanded(site) == Some(target))
        });
        let first = matched.next()?;
        matched.next().is_none().then_some(first)
    }

    pub(crate) fn expanded(&self, alias: &Site) -> Option<&Site> {
        self.targets.get(alias)
    }
}

impl SourceLinks for AliasLinks<'_> {
    fn definition(&self, site: &Site) -> Option<Site> {
        self.reference(site, LinkUse::Type, false)
    }

    fn project_data(&self, site: &Site) -> Option<Site> {
        self.reference(site, LinkUse::Injection, true)
    }

    fn probe(&self, request: LinkRequest<'_>) -> Candidates {
        let mut answer = self.links.probe(request);
        if request.question != LinkQuestion::Definition {
            return answer;
        }
        for site in &mut answer.sites {
            if let Some(terminal) = self.expanded(site) {
                *site = terminal.clone();
            }
        }
        answer
    }

    fn finish(&self, request: LinkRequest<'_>, accepted: bool) {
        self.links.finish(request, accepted);
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        self.links.implementation_targets(site)
    }

    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        self.links.module_file(site)
    }
}

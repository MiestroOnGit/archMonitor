//! Answer questions at exact source spans. The syntax and the decision about
//! what counts as an import, contract or collaborator stay in the frontend.

use super::{BoundScip, Place, Scip, DEFINITION, FILE};
use archmonitor_plugin_api::{Site, SourceLinks};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Span {
    file: usize,
    start: usize,
    end: usize,
}

/// A symbol is global to a build. Two builds can use the same name for different code.
type Key = (usize, usize);

#[derive(Default)]
pub(super) struct Lookup<'a> {
    files: HashMap<&'a Path, usize>,
    definitions: HashMap<Key, Vec<Span>>,
    implementations: HashMap<Key, Vec<Span>>,
}

impl<'a> Lookup<'a> {
    fn new(bound: &BoundScip<'a>) -> Self {
        let mut lookup = Self::default();
        for (&file, places) in &bound.places {
            let path = &bound.files[file].relative_path;
            lookup.files.insert(path, file);
            for place in places
                .iter()
                .filter(|p| p.unique_root && p.roles & DEFINITION != 0)
            {
                lookup.define(bound.scip, file, place);
            }
        }
        for sites in lookup.definitions.values_mut() {
            sites.sort_unstable();
            sites.dedup();
        }
        let relations = bound
            .scip
            .relations
            .iter()
            .filter(|r| r.is_implementation());
        for relation in relations {
            let Some(doc) = relation.document else {
                continue;
            };
            let index = bound.scip.documents[doc].index;
            let Some(target) = lookup.single((index, relation.to)) else {
                continue;
            };
            lookup
                .implementations
                .entry((doc, relation.from))
                .or_default()
                .push(target);
        }
        for targets in lookup.implementations.values_mut() {
            targets.sort_unstable();
            targets.dedup();
        }
        lookup
    }

    fn define(&mut self, scip: &Scip, file: usize, place: &Place) {
        let symbol = &scip.symbols[place.symbol];
        let is_file = symbol.kind == FILE && place.start == 0;
        if !is_file && (!place.has_name || place.start == place.end) {
            return;
        }
        let key = (scip.documents[place.document].index, place.symbol);
        let span = Span {
            file,
            start: place.start,
            end: place.end,
        };
        self.definitions.entry(key).or_default().push(span);
    }

    fn single(&self, key: Key) -> Option<Span> {
        let [only] = self.definitions.get(&key)?.as_slice() else {
            return None;
        };
        Some(*only)
    }
}

impl<'a> BoundScip<'a> {
    fn lookup(&self) -> &Lookup<'a> {
        self.lookup.get_or_init(|| Lookup::new(self))
    }

    fn at(&self, site: &Site) -> impl Iterator<Item = &Place> {
        let places = self
            .lookup()
            .files
            .get(site.file.as_path())
            .and_then(|file| self.places.get(file))
            .map_or(&[][..], |places| places.as_slice());
        let first = places.partition_point(|p| p.start < site.bytes.start);
        let (start, end) = (site.bytes.start, site.bytes.end);
        places[first..]
            .iter()
            .take_while(move |p| p.start == start)
            .filter(move |p| p.unique_root && p.end == end && start < end)
    }

    pub(crate) fn declined(&self, site: &Site) -> &'static str {
        if !self.allow_types {
            "comparison fallback"
        } else if self.at(site).next().is_none() {
            "missing occurrence"
        } else {
            "unverified or conflicting target"
        }
    }

    fn site(&self, span: Span) -> Site {
        Site::new(&self.files[span.file].relative_path, span.start..span.end)
    }

    // A type link can cross a stale re-export even if its endpoints still fit.
    fn current(&self, place: &Place) -> bool {
        !self
            .stale_indexes
            .contains(&self.scip.documents[place.document].index)
    }

    fn candidates(&self, site: &Site, module: bool) -> Option<&[Span]> {
        let mut answer = None;
        for place in self
            .at(site)
            .filter(|p| !p.is_definition && (module || self.current(p)))
        {
            let symbol = &self.scip.symbols[place.symbol];
            if (symbol.kind == FILE) != module || symbol.kind == u32::MAX {
                return None;
            }
            let key = (self.scip.documents[place.document].index, place.symbol);
            let target = self.lookup().definitions.get(&key)?.as_slice();
            if answer.is_some_and(|other| other != target) {
                return None;
            }
            answer = Some(target);
        }
        answer
    }

    fn target(&self, site: &Site, module: bool) -> Option<Span> {
        let [only] = self.candidates(site, module)? else {
            return None;
        };
        Some(*only)
    }

    fn targets(&self, site: &Site) -> Option<&[Span]> {
        let mut answer = None;
        let definitions = self
            .at(site)
            .filter(|p| p.roles & DEFINITION != 0 && p.has_name && self.current(p));
        for place in definitions {
            let index = self.scip.documents[place.document].index;
            self.lookup().single((index, place.symbol))?;
            let key = (place.document, place.symbol);
            let targets = self.lookup().implementations.get(&key)?;
            if answer.is_some_and(|other| other != targets.as_slice()) {
                return None;
            }
            answer = Some(targets.as_slice());
        }
        answer
    }
}

impl SourceLinks for BoundScip<'_> {
    fn definition(&self, site: &Site) -> Option<Site> {
        if !self.allow_types {
            return None;
        }
        self.target(site, false).map(|span| self.site(span))
    }

    fn declarations(&self, site: &Site) -> Vec<Site> {
        if !self.allow_types {
            return Vec::new();
        }
        self.candidates(site, false)
            .unwrap_or_default()
            .iter()
            .map(|s| self.site(*s))
            .collect()
    }

    fn module_file(&self, site: &Site) -> Option<PathBuf> {
        let span = self.target(site, true)?;
        let from = *self.lookup().files.get(site.file.as_path())?;
        self.shared_module(from, span.file)
            .then(|| self.files[span.file].relative_path.clone())
    }

    fn implementation_targets(&self, site: &Site) -> Vec<Site> {
        if !self.allow_types {
            return Vec::new();
        }
        self.targets(site)
            .unwrap_or_default()
            .iter()
            .map(|s| self.site(*s))
            .collect()
    }
}

impl BoundScip<'_> {
    /// Compare what each build can answer, without comparing symbol numbers.
    pub(super) fn evidence(&self, file: usize) -> Vec<(usize, usize, usize, u8)> {
        let mut sites: Vec<_> = self
            .places
            .get(&file)
            .into_iter()
            .flatten()
            .map(|p| {
                let key = (self.scip.documents[p.document].index, p.symbol);
                let resolved = self.lookup().definitions.contains_key(&key);
                let relation = self
                    .lookup()
                    .implementations
                    .contains_key(&(p.document, p.symbol));
                (
                    p.start,
                    p.end,
                    key.0,
                    u8::from(p.is_definition)
                        | (u8::from(resolved) << 1)
                        | (u8::from(relation) << 2),
                )
            })
            .collect();
        sites.sort_unstable();
        sites.dedup();
        sites
    }
}

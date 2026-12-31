use super::links::Lookup;
use super::{documents, Place, Scip, ScipError};
use crate::scope::path_inside;
use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Which project files have symbols in an index, using the same path and position
/// checks as no_unused_code. A document without occurrences supplies no evidence.
#[derive(Debug)]
pub struct ScipCoverage {
    pub covered: BTreeSet<PathBuf>,
    pub stale: Vec<PathBuf>,
}

impl ScipCoverage {
    pub fn read(paths: &[PathBuf], root: &Path, files: &[SourceFile]) -> Result<Self, ScipError> {
        Ok(Self::of(&Scip::read(paths)?, root, files))
    }

    pub fn with_roots(
        paths: &[PathBuf],
        root: &Path,
        files: &[SourceFile],
    ) -> Result<(Self, Vec<Option<PathBuf>>), ScipError> {
        let scip = Scip::read(paths)?;
        let roots = scip
            .roots
            .iter()
            .map(|r| path_inside(Path::new(r), root).map(PathBuf::from))
            .collect();
        Ok((Self::of(&scip, root, files), roots))
    }

    pub(crate) fn of(scip: &Scip, root: &Path, files: &[SourceFile]) -> Self {
        BoundScip::bind(scip, root, files, |_| true).coverage()
    }
}

/// The documents that fit one version of the project.
pub(crate) struct BoundScip<'a> {
    pub(crate) scip: &'a Scip,
    pub(super) owners: HashMap<usize, Vec<usize>>,
    pub(crate) places: HashMap<usize, Vec<Place>>,
    pub(crate) stale: Vec<PathBuf>,
    pub(crate) fallback_files: HashSet<usize>,
    pub(crate) fallback_uses: HashSet<(usize, usize, usize)>,
    /// A changed re-export can change a type without editing either endpoint.
    pub(crate) allow_types: bool,
    changed_modules: HashSet<OsString>,
    unshared: HashSet<usize>,
    pub(super) stale_indexes: HashSet<usize>,
    indexed: usize,
    pub(super) files: &'a [SourceFile],
    pub(super) lookup: OnceLock<Lookup<'a>>,
}

impl<'a> BoundScip<'a> {
    pub(crate) fn bind(
        scip: &'a Scip,
        root: &Path,
        files: &'a [SourceFile],
        is_indexed: impl Fn(&SourceFile) -> bool,
    ) -> Self {
        let matched = documents::places(scip, root, files, is_indexed);
        let stale_only = matched
            .stale_files
            .iter()
            .filter(|i| !matched.places.contains_key(i))
            .count();
        let mut stale: Vec<_> = matched
            .stale_files
            .iter()
            .map(|&file| files[file].relative_path.clone())
            .collect();
        stale.sort();
        Self {
            files,
            allow_types: true,
            changed_modules: HashSet::new(),
            unshared: HashSet::new(),
            lookup: OnceLock::new(),
            scip,
            indexed: matched.places.len() + stale_only,
            owners: matched.owners,
            places: matched.places,
            fallback_files: HashSet::new(),
            fallback_uses: HashSet::new(),
            stale_indexes: matched.stale_indexes,
            stale,
        }
    }

    /// An added or removed module can shadow an index file with the same import
    /// name. Unrelated additions leave direct file links usable on both sides.
    pub(crate) fn compare_with(&mut self, peers: &[SourceFile]) {
        let mut other: HashMap<_, _> = peers
            .iter()
            .map(|f| (f.relative_path.as_path(), f))
            .collect();
        for (id, file) in self.files.iter().enumerate() {
            let path = file.relative_path.as_path();
            if let Some(peer) = other.remove(path) {
                self.allow_types &= file.contents == peer.contents;
            } else {
                self.unshared.insert(id);
                self.changed_modules.insert(module_name(path).to_owned());
            }
        }
        self.changed_modules
            .extend(other.into_keys().map(|p| module_name(p).to_owned()));
        self.allow_types &= self.changed_modules.is_empty();
    }

    pub(super) fn shared_module(&self, from: usize, to: usize) -> bool {
        !self.unshared.contains(&from)
            && !self.unshared.contains(&to)
            && !self
                .changed_modules
                .contains(module_name(&self.files[to].relative_path))
    }

    /// Ignore relations in other projects and in stale builds. Their targets
    /// can be library symbols, but their source must belong to this view.
    pub(crate) fn usage_relations(&self) -> impl Iterator<Item = (usize, usize)> + use<'_, 'a> {
        let here: HashSet<_> = self
            .places
            .values()
            .flatten()
            .filter(|p| p.is_definition)
            .map(|p| (p.document, p.symbol))
            .collect();
        self.scip.relations.iter().filter_map(move |r| {
            let doc = r.document?;
            let index = self.scip.documents[doc].index;
            (r.joins_uses()
                && here.contains(&(doc, r.from))
                && !self.stale_indexes.contains(&index))
            .then_some((r.from, r.to))
        })
    }

    pub(crate) fn is_snapshot(&self) -> bool {
        self.scip.verified.is_some()
    }

    pub(crate) fn skip_unpaired(&mut self) {
        if self.is_snapshot() {
            self.fallback_files
                .extend((0..self.files.len()).filter(|f| !self.places.contains_key(f)));
        }
        if !self.scip.skipped.is_empty() {
            self.fallback_files.extend(self.places.keys().copied());
            self.stale_indexes.extend(&self.scip.skipped);
            self.retain_current_uses();
            self.fallback_files
                .retain(|file| !self.places.contains_key(file));
        }
    }

    pub(crate) fn mask_uses<'s>(
        &mut self,
        sites: impl Iterator<Item = &'s archmonitor_plugin_api::Site>,
    ) {
        let mut hidden: HashMap<_, HashSet<_>> = HashMap::new();
        for site in sites {
            hidden
                .entry(&site.file)
                .or_default()
                .insert((site.bytes.start, site.bytes.end));
        }
        if hidden.is_empty() {
            return;
        }
        for (i, places) in &mut self.places {
            if let Some(ranges) = hidden.get(&self.files[*i].relative_path) {
                places.retain(|p| p.is_definition || !ranges.contains(&(p.start, p.end)));
                self.fallback_uses
                    .extend(ranges.iter().map(|&(start, end)| (*i, start, end)));
            }
        }
        self.lookup.take();
    }

    pub(crate) fn retain_current_uses(&mut self) {
        if self.stale_indexes.is_empty() {
            return;
        }
        self.places.retain(|_, places| {
            places.retain(|p| {
                !self
                    .stale_indexes
                    .contains(&self.scip.documents[p.document].index)
            });
            !places.is_empty()
        });
        self.lookup.take();
    }

    pub(crate) fn indexed(&self) -> usize {
        self.indexed
    }

    pub(crate) fn coverage(&self) -> ScipCoverage {
        let covered = self
            .places
            .iter()
            .filter(|(_, names)| {
                names.iter().any(|p| {
                    p.start < p.end
                        || (p.start == 0
                            && p.roles & super::DEFINITION != 0
                            && self.scip.symbols[p.symbol].kind == super::FILE)
                })
            })
            .map(|(i, _)| self.files[*i].relative_path.clone())
            .collect();
        ScipCoverage {
            covered,
            stale: self.stale.clone(),
        }
    }
}

fn module_name(path: &Path) -> &OsStr {
    let stem = path.file_stem().unwrap_or_default();
    if stem == "index" || stem == "__init__" {
        return path.parent().and_then(Path::file_name).unwrap_or(stem);
    }
    stem
}

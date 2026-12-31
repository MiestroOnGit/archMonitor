use super::links::Lookup;
use super::{documents, Place, Scip, ScipError};
use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeSet, HashMap, HashSet};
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

    pub(crate) fn of(scip: &Scip, root: &Path, files: &[SourceFile]) -> Self {
        BoundScip::bind(scip, root, files, |_| true).coverage()
    }
}

/// The documents that fit one version of the project.
pub(crate) struct BoundScip<'a> {
    pub(crate) scip: &'a Scip,
    pub(crate) places: HashMap<usize, Vec<Place>>,
    pub(crate) stale: Vec<PathBuf>,
    /// A changed re-export can change a type without editing either endpoint.
    pub(crate) allow_types: bool,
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
            lookup: OnceLock::new(),
            scip,
            indexed: matched.places.len() + stale_only,
            places: matched.places,
            stale_indexes: matched.stale_indexes,
            stale,
        }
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

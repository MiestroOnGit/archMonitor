use super::{documents, Place, Scip, ScipError};
use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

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
        BoundScip::bind(scip, root, files, |_| true).coverage(files)
    }
}

/// The documents that fit one version of the project.
pub(crate) struct BoundScip<'a> {
    pub(crate) scip: &'a Scip,
    pub(crate) places: HashMap<usize, Vec<Place>>,
    pub(crate) stale: Vec<PathBuf>,
}

impl<'a> BoundScip<'a> {
    pub(crate) fn bind(
        scip: &'a Scip,
        root: &Path,
        files: &[SourceFile],
        is_indexed: impl Fn(&SourceFile) -> bool,
    ) -> Self {
        let mut places = documents::places(scip, root, files, is_indexed);
        let removed: Vec<_> = documents::stale(scip, &places).collect();
        let mut stale = Vec::new();
        for file in removed {
            places.remove(&file);
            stale.push(files[file].relative_path.clone());
        }
        stale.sort();
        Self {
            scip,
            places,
            stale,
        }
    }

    pub(crate) fn indexed(&self) -> usize {
        self.places.len() + self.stale.len()
    }

    pub(crate) fn coverage(&self, files: &[SourceFile]) -> ScipCoverage {
        let covered = self
            .places
            .iter()
            .filter(|(_, names)| !names.is_empty())
            .map(|(i, _)| files[*i].relative_path.clone())
            .collect();
        ScipCoverage {
            covered,
            stale: self.stale.clone(),
        }
    }
}

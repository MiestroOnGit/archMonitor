//! Which functions nothing uses, by the source and by SCIP indexes.

mod documents;
mod extract;
mod families;
mod judge;

use crate::scip::{Scip, ScipError};
use archmonitor_plugin_api::{LanguageFrontend, LanguageId, SourceFile};
use extract::read;
use judge::Judge;
use std::collections::BTreeSet;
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
        let mut places = documents::places(scip, root, files, |_| true);
        let mut stale = discard_stale(scip, files, &mut places);
        stale.sort();
        let covered = places
            .into_iter()
            .filter(|(_, names)| !names.is_empty())
            .map(|(i, _)| files[i].relative_path.clone())
            .collect();
        Self { covered, stale }
    }
}

fn discard_stale(
    scip: &Scip,
    files: &[SourceFile],
    places: &mut std::collections::HashMap<usize, Vec<documents::Place>>,
) -> Vec<PathBuf> {
    let stale: Vec<_> = documents::stale(scip, places).collect();
    for file in &stale {
        places.remove(file);
    }
    stale
        .into_iter()
        .map(|i| files[i].relative_path.clone())
        .collect()
}

/// A function that nothing uses.
#[derive(Clone, Debug)]
pub(crate) struct UnusedFunction {
    pub(crate) file: PathBuf,
    pub(crate) language: LanguageId,
    pub(crate) line: u32,
    /// The full declaration, such as `com.shop.Cart.total(int)`.
    pub(crate) signature: String,
    /// The full names of the functions that a call of it could name: its own and those
    /// that override it.
    pub(crate) names: Vec<String>,
    /// Whether the package of the file belongs before these names.
    pub(crate) needs_package: bool,
    pub(crate) separator: &'static str,
    pub(crate) in_test: bool,
}

/// What a check learns about the uses.
#[derive(Debug, Default)]
pub(crate) struct Usage {
    pub(crate) unused: Vec<UnusedFunction>,
    /// The languages whose frontends cannot tell.
    pub(crate) without: BTreeSet<LanguageId>,
    /// The files that changed since an index was written, and how many it is about.
    pub(crate) stale: Vec<PathBuf>,
    pub(crate) indexed: usize,
}

/// Find the functions without a use. `root` is the directory of the project, and an index
/// only counts for the files that `is_indexed` names.
pub(crate) fn find_unused(
    files: &[SourceFile],
    frontends: &[Box<dyn LanguageFrontend>],
    scip: &Scip,
    root: &Path,
    is_indexed: impl Fn(&SourceFile) -> bool,
) -> Usage {
    let (facts, without) = read(files, frontends);
    let mut places = documents::places(scip, root, files, is_indexed);
    let mut usage = Usage {
        without,
        indexed: places.len(),
        stale: discard_stale(scip, files, &mut places),
        unused: Vec::new(),
    };
    usage.stale.sort();
    usage.unused = Judge::new(files, &facts, scip, &places).unused();
    usage
}

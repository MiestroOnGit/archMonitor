//! Indexes produced separately for the two real checkouts. The caller has
//! validated the inputs and the build profiles against the snapshot manifests.

use super::{BoundScip, Scip, ScipError};
use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub struct ComparisonIndexes {
    before: Version,
    after: Version,
}

struct Version {
    index: Rc<Scip>,
    files: BTreeSet<PathBuf>,
}

type Snapshot<'a> = (&'a Path, &'a [SourceFile], &'a [(PathBuf, Option<PathBuf>)]);

fn load((root, _, paths): Snapshot<'_>) -> Result<Scip, ScipError> {
    let files: Vec<_> = paths.iter().map(|p| p.0.clone()).collect();
    let mut index = Scip::read(&files)?;
    for (recorded, (_, dir)) in index.roots.iter_mut().zip(paths) {
        if let Some(dir) = dir {
            *recorded = archmonitor_plugin_api::slash_path(&root.join(dir));
        }
    }
    Ok(index)
}

impl ComparisonIndexes {
    pub fn has_gaps(&self) -> bool {
        !self.after.index.skipped.is_empty()
    }

    pub fn read(
        before: Snapshot<'_>,
        after: Snapshot<'_>,
        _renames: &HashMap<PathBuf, PathBuf>,
    ) -> Result<Option<Self>, ScipError> {
        let old = load(before)?;
        let new = load(after)?;
        let a = BoundScip::bind(&old, before.0, before.1, |_| true);
        let b = BoundScip::bind(&new, after.0, after.1, |_| true);
        let covered_a = a.coverage();
        let covered_b = b.coverage();
        if old.producers != new.producers
            || !a.stale.is_empty()
            || !b.stale.is_empty()
            || covered_a.covered.len() != before.1.len()
            || covered_b.covered.len() != after.1.len()
        {
            return Ok(None);
        }
        drop((a, b));
        Ok(Some(Self {
            before: Version {
                index: Rc::new(old),
                files: covered_a.covered,
            },
            after: Version {
                index: Rc::new(new),
                files: covered_b.covered,
            },
        }))
    }

    pub(crate) fn select(&self, current: bool, files: &[SourceFile]) -> Option<Rc<Scip>> {
        let side = if current { &self.after } else { &self.before };
        let fits = files.len() == side.files.len()
            && files.iter().all(|f| side.files.contains(&f.relative_path));
        fits.then(|| side.index.clone())
    }
}

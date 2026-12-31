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

impl ComparisonIndexes {
    pub fn read(
        before: (&Path, &[SourceFile], &[PathBuf]),
        after: (&Path, &[SourceFile], &[PathBuf]),
    ) -> Result<Option<Self>, ScipError> {
        let old = Rc::new(Scip::read(before.2)?);
        let new = Rc::new(Scip::read(after.2)?);
        let a = BoundScip::bind(&old, before.0, before.1, |_| true);
        let b = BoundScip::bind(&new, after.0, after.1, |_| true);
        let covered_a = a.coverage();
        let covered_b = b.coverage();
        if old.producers != new.producers
            || !a.stale.is_empty()
            || !b.stale.is_empty()
            || covered_a.covered.len() != before.1.len()
            || covered_b.covered.len() != after.1.len()
            || !comparable(&a, &b)
        {
            return Ok(None);
        }
        drop((a, b));
        Ok(Some(Self {
            before: Version {
                index: old,
                files: covered_a.covered,
            },
            after: Version {
                index: new,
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

// A vanished occurrence in unchanged code must not look like a regression.
// Targets may legitimately change through a re-export on another line.
fn comparable(old: &BoundScip<'_>, new: &BoundScip<'_>) -> bool {
    let by_name: HashMap<_, _> = old
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| (&f.relative_path, i))
        .collect();
    for (i, file) in new.files.iter().enumerate() {
        let Some(&j) = by_name.get(&file.relative_path) else {
            continue;
        };
        if file.contents == old.files[j].contents && new.evidence(i) != old.evidence(j) {
            return false;
        }
    }
    true
}

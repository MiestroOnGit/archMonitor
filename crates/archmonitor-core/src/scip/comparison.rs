//! Indexes produced separately for the two real checkouts. The caller has
//! validated the inputs and the build profiles against the snapshot manifests.

use super::{BoundScip, Scip, ScipError};
use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub struct ComparisonIndexes {
    before: Rc<Scip>,
    after: Rc<Scip>,
}

type Snapshot<'a> = (&'a Path, &'a [SourceFile], &'a [(PathBuf, Option<PathBuf>)]);

fn load((root, _, paths): Snapshot<'_>) -> Result<Scip, ScipError> {
    let files: Vec<_> = paths.iter().map(|p| p.0.clone()).collect();
    let mut index = Scip::read(&files)?;
    let mut checkout = None;
    for (recorded, (path, dir)) in index.roots.iter_mut().zip(paths) {
        if let Some(dir) = dir {
            // A portable snapshot can move the checkout, but each job must
            // retain its original path relative to that same checkout.
            let original = Path::new(recorded);
            let base = original.ancestors().nth(dir.components().count());
            if !original.ends_with(dir) || (checkout.is_some() && checkout.as_deref() != base) {
                return Err(ScipError::SnapshotRoot { path: path.clone() });
            }
            checkout = base.map(Path::to_path_buf);
            *recorded = archmonitor_plugin_api::slash_path(&root.join(dir));
        }
    }
    Ok(index)
}

impl ComparisonIndexes {
    pub fn has_gaps(&self) -> bool {
        !self.before.skipped.is_empty() || !self.after.skipped.is_empty()
    }

    pub fn read(
        before: Snapshot<'_>,
        after: Snapshot<'_>,
        _renames: &HashMap<PathBuf, PathBuf>,
    ) -> Result<Option<Self>, ScipError> {
        if before.2.len() != after.2.len() {
            return Ok(None);
        }
        let jobs: Vec<_> = (0..before.2.len()).map(|i| i.to_string()).collect();
        Self::read_jobs(before, after, [&jobs, &jobs])
    }

    /// Each manifest lists jobs in the same order as its file paths. Their
    /// positions can differ between checkouts, so compare by the stable job key.
    pub fn read_jobs(
        before: Snapshot<'_>,
        after: Snapshot<'_>,
        jobs: [&[String]; 2],
    ) -> Result<Option<Self>, ScipError> {
        let mut old = load(before)?;
        let mut new = load(after)?;
        if jobs[0].len() != old.producers.len()
            || jobs[1].len() != new.producers.len()
            || old.roots.len() != old.producers.len()
            || new.roots.len() != new.producers.len()
        {
            return Ok(None);
        }
        let a = BoundScip::bind(&old, before.0, before.1, |_| true);
        let b = BoundScip::bind(&new, after.0, after.1, |_| true);
        let covered_a = a.coverage();
        let covered_b = b.coverage();
        if !a.stale.is_empty()
            || !b.stale.is_empty()
            || covered_a.covered.len() != before.1.len()
            || covered_b.covered.len() != after.1.len()
        {
            return Ok(None);
        }
        let Some([skip_old, skip_new]) = unmatched([&a, &b], jobs) else {
            return Ok(None);
        };
        drop((a, b));
        old.skipped = skip_old;
        new.skipped = skip_new;
        old.verified = Some(verified_paths(covered_a.covered));
        new.verified = Some(verified_paths(covered_b.covered));
        Ok(Some(Self {
            before: Rc::new(old),
            after: Rc::new(new),
        }))
    }

    pub(crate) fn select(&self, current: bool) -> Rc<Scip> {
        if current {
            self.after.clone()
        } else {
            self.before.clone()
        }
    }
}

fn verified_paths(files: BTreeSet<PathBuf>) -> std::collections::HashSet<String> {
    files
        .iter()
        .map(|p| archmonitor_plugin_api::slash_path(p))
        .collect()
}

/// Discard an unmatched build and any job sharing one of its documents.
/// Repeating this across the two snapshots also catches transitive overlap.
fn unmatched(sides: [&BoundScip<'_>; 2], jobs: [&[String]; 2]) -> Option<[BTreeSet<usize>; 2]> {
    let [old, new] = [0, 1].map(|i| {
        jobs[i]
            .iter()
            .zip(&sides[i].scip.producers)
            .collect::<HashMap<_, _>>()
    });
    if old.len() != jobs[0].len() || new.len() != jobs[1].len() {
        return None;
    }
    let mut common = BTreeSet::new();
    for (key, producer) in old {
        if let Some(other) = new.get(key) {
            if producer != *other {
                return None;
            }
            common.insert(key);
        }
    }
    while !common.is_empty() {
        let original = common.len();
        for (side, keys) in sides.iter().zip(jobs) {
            drop_overlaps(side, keys, &mut common);
        }
        if common.len() == original {
            return Some(jobs.map(|keys| {
                keys.iter()
                    .enumerate()
                    .filter_map(|(i, key)| (!common.contains(key)).then_some(i))
                    .collect()
            }));
        }
    }
    None
}

fn drop_overlaps(side: &BoundScip<'_>, keys: &[String], common: &mut BTreeSet<&String>) {
    if keys.len() == common.len() {
        return;
    }
    for places in side.places.values() {
        let owners = places
            .iter()
            .map(|p| &keys[side.scip.documents[p.document].index]);
        if owners.clone().any(|key| !common.contains(key)) {
            for key in owners {
                common.remove(key);
            }
        }
    }
}

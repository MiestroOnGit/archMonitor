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
        renames: &HashMap<PathBuf, PathBuf>,
    ) -> Result<Option<Self>, ScipError> {
        let mut old = load(before)?;
        let mut new = load(after)?;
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
        let gaps = asymmetric(&a, &b, renames);
        drop((a, b));
        old.skipped.clone_from(&gaps);
        new.skipped = gaps;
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

// A vanished occurrence in unchanged code must not look like a regression.
// Targets may legitimately change through a re-export on another line.
fn asymmetric(
    old: &BoundScip<'_>,
    new: &BoundScip<'_>,
    moved: &HashMap<PathBuf, PathBuf>,
) -> BTreeSet<usize> {
    let by_name: HashMap<_, _> = old
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| (moved.get(&f.relative_path).unwrap_or(&f.relative_path), i))
        .collect();
    let mut gaps = BTreeSet::new();
    for (i, file) in new.files.iter().enumerate() {
        let Some(&j) = by_name.get(&file.relative_path) else {
            continue;
        };
        let a = old.evidence(j);
        let b = new.evidence(i);
        if file.contents == old.files[j].contents && a == b {
            continue;
        }
        let left = lines(&old.files[j].contents, a);
        let right = lines(&file.contents, b);
        for (line, first) in left {
            let Some(second) = right.get(line) else {
                continue;
            };
            for (a, b) in first.iter().zip(second) {
                gaps.extend(a.symmetric_difference(b).map(|entry| entry.0));
            }
        }
    }
    gaps
}

type Sites = BTreeSet<(usize, usize, usize, u8)>;

// Keep repeated lines separate so removing a call does not look like
// incomplete evidence for the same spelling elsewhere.
fn lines(text: &str, evidence: Vec<(usize, usize, usize, u8)>) -> HashMap<&str, Vec<Sites>> {
    let mut result = HashMap::<_, Vec<_>>::new();
    let mut sites = evidence.into_iter().peekable();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let end = start + line.len();
        let indent = line.len() - line.trim_start().len();
        let mut here = Sites::new();
        while let Some((from, to, job, kind)) = sites.next_if(|s| s.0 < end) {
            here.insert((job, from.saturating_sub(start + indent), to - from, kind));
        }
        result.entry(line.trim()).or_default().push(here);
        start = end;
    }
    result
}

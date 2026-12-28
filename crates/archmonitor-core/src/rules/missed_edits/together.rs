//! Count which files the commits edited together.

use super::noise::is_noise;
use crate::history::{FileEdit, Past};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

// Measured on pull requests of coding agents in 38 repositories.

/// A commit with more files says little about which of them belong together.
const MOST_FILES: usize = 20;
/// The commits that two files need to have in common.
const LEAST_COMMITS: usize = 7;
/// Of the commits that edit the one file, how many edit the other as well.
const LEAST_PERCENT: usize = 90;

/// A file of the change, and one that is not in it but usually changes with it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Pair {
    pub(super) edited: PathBuf,
    pub(super) missed: PathBuf,
    /// The commits that edited both.
    pub(super) both: usize,
    /// All commits that edited the first.
    pub(super) all: usize,
}

impl Pair {
    /// The same pair with paths relative to `directory`, if both files are in it.
    pub(super) fn below(self, directory: &Path) -> Option<Self> {
        Some(Self {
            edited: self.edited.strip_prefix(directory).ok()?.to_path_buf(),
            missed: self.missed.strip_prefix(directory).ok()?.to_path_buf(),
            ..self
        })
    }

    pub(super) fn is_stronger_than(&self, other: &Self) -> bool {
        let share = (self.both * other.all).cmp(&(other.both * self.all));
        share.then(self.both.cmp(&other.both)).is_gt()
    }
}

/// Every pair of which the change has only the first file.
pub(super) fn pairs(past: &Past) -> Vec<Pair> {
    let edited = counted(&past.change);
    if edited.len() > MOST_FILES {
        return Vec::new();
    }
    let commits = Commits::read(&past.commits);
    let old_name = |edit: &FileEdit| edit.moved_from.as_ref().unwrap_or(&edit.path).clone();
    let in_change: HashSet<PathBuf> = past.change.iter().map(old_name).collect();
    let mut pairs = Vec::new();
    for edit in edited {
        let old = old_name(edit);
        if !commits.has(&old) {
            continue;
        }
        let with_it = commits.small.iter().filter(|files| files.contains(&old));
        let with_it: Vec<_> = with_it.collect();
        let mut both: BTreeMap<&PathBuf, usize> = BTreeMap::new();
        for file in with_it.iter().copied().flatten() {
            *both.entry(file).or_default() += 1;
        }
        let all = with_it.len();
        let usual = both.into_iter().filter(|(file, both)| {
            *both >= LEAST_COMMITS
                && both * 100 >= all * LEAST_PERCENT
                && commits.has(file)
                && !in_change.contains(*file)
        });
        pairs.extend(usual.map(|(file, both)| Pair {
            edited: edit.path.clone(),
            missed: file.clone(),
            both,
            all,
        }));
    }
    pairs
}

/// The edits that say something about which files belong together.
fn counted(edits: &[FileEdit]) -> Vec<&FileEdit> {
    let edits = edits.iter();
    edits
        .filter(|edit| edit.is_edited && !is_noise(&edit.path))
        .collect()
}

/// The commits before the change. Files have the names that they had last.
struct Commits {
    /// The files of each commit that is small enough.
    small: Vec<BTreeSet<PathBuf>>,
    removed: HashSet<PathBuf>,
}

impl Commits {
    fn read(commits: &[Vec<FileEdit>]) -> Self {
        let mut names = LastNames::default();
        let mut small = Vec::new();
        // The newest commit that has a file tells whether it is still there.
        let mut is_removed = HashMap::new();
        for commit in commits {
            let files = commit.iter();
            let files = files.filter_map(|it| Some((names.of(&it.path)?, it.is_removed)));
            for (name, removed) in files {
                is_removed.entry(name).or_insert(removed);
            }
            let edited = counted(commit);
            if edited.len() <= MOST_FILES {
                small.push(edited.iter().filter_map(|it| names.of(&it.path)).collect());
            }
            names.go_before(commit);
        }
        is_removed.retain(|_, is_removed| *is_removed);
        let removed = is_removed.into_keys().collect();
        Self { small, removed }
    }

    fn has(&self, file: &PathBuf) -> bool {
        !self.removed.contains(file)
    }
}

/// How files are called at the end of the history, by the name that they have in a commit.
#[derive(Default)]
struct LastNames(HashMap<PathBuf, Option<PathBuf>>);

impl LastNames {
    /// `None` for a file that made room for another one with its name.
    fn of(&self, file: &Path) -> Option<PathBuf> {
        let known = self.0.get(file).cloned();
        known.unwrap_or_else(|| Some(file.to_path_buf()))
    }

    /// Go on to the names from before `commit`.
    fn go_before(&mut self, commit: &[FileEdit]) {
        let moved = commit.iter().filter_map(|edit| {
            let old = edit.moved_from.as_ref()?;
            Some((old.clone(), edit.path.clone(), self.of(&edit.path)))
        });
        let moved: Vec<_> = moved.collect();
        for (_, new, _) in &moved {
            self.0.insert(new.clone(), None);
        }
        for (old, _, last) in moved {
            self.0.insert(old, last);
        }
    }
}

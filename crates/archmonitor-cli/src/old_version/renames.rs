//! Which files got another name.

use super::OldVersion;
use anyhow::Result;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

impl OldVersion {
    /// The files of the project that got another name since, from old to new.
    pub fn renames(&self) -> Result<HashMap<PathBuf, PathBuf>> {
        let project = self.project_directory()?;
        let below_project = |path: PathBuf| {
            let path = path.strip_prefix(project);
            path.ok().map(Path::to_path_buf)
        };
        let renames = self.renames_in_repository()?.into_iter();
        Ok(renames
            .filter_map(|(old, new)| Some((below_project(old)?, below_project(new)?)))
            .collect())
    }

    /// The same for the whole repository, with paths relative to it.
    pub(super) fn renames_in_repository(&self) -> Result<Vec<(PathBuf, PathBuf)>> {
        // Files that Git does not know yet can be the new name of another one. A
        // directory that Git cannot add holds none, so a failure is fine.
        let _ = self.git(&[
            "add",
            "--intent-to-add",
            "--ignore-removal",
            "--ignore-errors",
            "--",
            ".",
        ]);
        let fields = self.changed(&["--diff-filter=R", "--name-status"])?;
        let renames = fields.as_chunks().0.iter();
        let renames = renames.map(|[_, old, new]| (PathBuf::from(old), PathBuf::from(new)));
        let mut renames: Vec<(PathBuf, PathBuf)> = renames.collect();
        renames.extend(self.renames_with_filters()?);
        Ok(renames)
    }

    /// The new names of files that have a filter. Git would have to run it to see them.
    /// The copy has the old files as they were in the working tree.
    fn renames_with_filters(&self) -> Result<Vec<(PathBuf, PathBuf)>> {
        if self.filtered.is_empty() {
            return Ok(Vec::new());
        }
        let removed = self.changed(&["--diff-filter=D", "--name-only"])?;
        let removed = removed.into_iter().map(PathBuf::from);
        let added = self.changed(&["--diff-filter=A", "--name-only"])?;
        let mut added: Vec<PathBuf> = added.into_iter().map(PathBuf::from).collect();
        let mut renames = Vec::new();
        for old in removed.filter(|path| self.filtered.contains(path)) {
            let text = fs::read(self.tree().join(&old)).unwrap_or_default();
            let alike = |new: &PathBuf| {
                let now = fs::read(self.working_tree.join(new)).unwrap_or_default();
                (new.extension() == old.extension()).then(|| percent_alike(&text, &now))
            };
            let new = added.iter().enumerate();
            let new = new.filter_map(|(index, new)| Some((alike(new)?, index)));
            // Git wants as much, too.
            let best = new.filter(|(alike, _)| *alike >= 50).max();
            renames.extend(best.map(|(_, index)| (old, added.swap_remove(index))));
        }
        Ok(renames)
    }

    /// What Git prints about the changes since, separated by zeros.
    fn changed(&self, args: &[&str]) -> Result<Vec<String>> {
        let output = self.git(&[&["diff", "--find-renames", "-z"], args].concat())?;
        let output = String::from_utf8_lossy(&output.stdout);
        let fields = output.split('\0').filter(|field| !field.is_empty());
        Ok(fields.map(str::to_string).collect())
    }
}

/// How much of the longer text is lines that the other one has as well. Git can have
/// written one of them with other line ends.
fn percent_alike(left: &[u8], right: &[u8]) -> usize {
    let (left, right) = (lines_of(left), lines_of(right));
    let size = |lines: &[&[u8]]| lines.iter().map(|line| line.len() + 1).sum::<usize>();
    let longer = size(&left).max(size(&right));
    let mut lines: HashMap<&[u8], usize> = HashMap::new();
    for line in left {
        *lines.entry(line).or_default() += 1;
    }
    let mut same = 0;
    for line in right {
        if let Some(count) = lines.get_mut(line).filter(|count| **count > 0) {
            *count -= 1;
            same += line.len() + 1;
        }
    }
    same * 100 / longer.max(1)
}

fn lines_of(text: &[u8]) -> Vec<&[u8]> {
    let lines = text.split_inclusive(|byte| *byte == b'\n');
    let lines = lines.map(|line| line.strip_suffix(b"\n").unwrap_or(line));
    lines
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .collect()
}

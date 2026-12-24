//! The directories that an entry of `members` names.

use super::glob::NamePattern;
use std::fs;
use std::path::{Path, PathBuf};

/// Directories that `pattern` names, relative to `workspace_dir`. As in Cargo,
/// each part between slashes is matched on its own, so the `*` of `shop-*` and
/// of `plugins/*/core` stays within one directory name. Only `**` goes deeper.
pub(super) fn member_dirs(workspace_dir: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::new()];
    for part in pattern.split(std::path::is_separator) {
        let step = |dir| step_into(workspace_dir, dir, part);
        dirs = dirs.into_iter().flat_map(step).collect();
    }
    dirs
}

fn step_into(workspace_dir: &Path, mut dir: PathBuf, part: &str) -> Vec<PathBuf> {
    match part {
        "" | "." => vec![dir],
        // A path that leaves the workspace directory names no member in it.
        ".." if dir.pop() => vec![dir],
        ".." => Vec::new(),
        "**" => dirs_below(workspace_dir, dir),
        part => match NamePattern::parse(part) {
            Some(pattern) => matching_children(workspace_dir, &dir, &pattern),
            None => vec![dir.join(part)],
        },
    }
}

fn matching_children(workspace_dir: &Path, dir: &Path, pattern: &NamePattern) -> Vec<PathBuf> {
    let entries = fs::read_dir(workspace_dir.join(dir)).into_iter().flatten();
    let names = entries.flatten().filter_map(|entry| {
        let name = entry.file_name();
        let matches = pattern.matches(name.to_str()?) && entry.path().is_dir();
        matches.then_some(name)
    });
    names.map(|name| dir.join(name)).collect()
}

/// `dir` and every directory below it.
fn dirs_below(workspace_dir: &Path, dir: PathBuf) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut open = vec![dir];
    while let Some(dir) = open.pop() {
        let entries = fs::read_dir(workspace_dir.join(&dir)).into_iter().flatten();
        // A link can lead back up, so only real directories are entered.
        let real = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
        open.extend(real.map(|entry| dir.join(entry.file_name())));
        found.push(dir);
    }
    found
}

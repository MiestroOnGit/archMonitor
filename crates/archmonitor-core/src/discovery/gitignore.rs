//! Which files the `.gitignore` files of a project name.

use super::git_pattern::Pattern;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The `.gitignore` files around a directory, read when a path needs them.
pub(super) struct Gitignores {
    /// No file above this directory counts.
    top: PathBuf,
    known: Mutex<HashMap<PathBuf, Option<Arc<Rules>>>>,
}

/// What the `.gitignore` of a directory says.
struct Rules {
    directory: PathBuf,
    lines: Vec<Line>,
    /// The next rules above, in the same repository.
    above: Option<Arc<Rules>>,
}

struct Line {
    pattern: Pattern,
    /// A line that starts with `!` takes a path back.
    ignores: bool,
    only_directories: bool,
    /// A pattern without a `/` matches a name at any depth.
    is_name: bool,
}

impl Gitignores {
    /// Like Git, look above `start` up to the root of its repository. Without one, no
    /// `.gitignore` above `start` counts.
    pub(super) fn around(start: &Path) -> Self {
        let repository = start.ancestors().find(|directory| is_repository(directory));
        Self {
            top: repository.unwrap_or(start).to_path_buf(),
            known: Mutex::default(),
        }
    }

    /// Whether a `.gitignore` names `path` itself. The closest one that says something
    /// about it counts, and the last line there that does.
    pub(super) fn is_ignored(&self, path: &Path, is_directory: bool) -> bool {
        let mut rules = path.parent().and_then(|directory| self.rules_in(directory));
        while let Some(found) = rules {
            if let Some(ignores) = found.verdict(path, is_directory) {
                return ignores;
            }
            rules = found.above.clone();
        }
        false
    }

    /// Whether a `.gitignore` names the file at `path` or a directory that it is in.
    pub(super) fn is_hidden(&self, path: &Path) -> bool {
        path.ancestors()
            .take_while(|it| *it != self.top && it.starts_with(&self.top))
            .any(|it| self.is_ignored(it, it != path))
    }

    /// The rules for the entries of `directory`.
    fn rules_in(&self, directory: &Path) -> Option<Arc<Rules>> {
        if let Some(known) = self.lock().get(directory) {
            return known.clone();
        }
        // A repository inside another one has its own rules.
        let is_top = directory == self.top || is_repository(directory);
        let parent = directory.parent().filter(|_| !is_top);
        let above = parent.and_then(|parent| self.rules_in(parent));
        let lines = read_lines(&directory.join(".gitignore"));
        let rules = if lines.is_empty() {
            above
        } else {
            Some(Arc::new(Rules {
                directory: directory.to_path_buf(),
                lines,
                above,
            }))
        };
        self.lock().insert(directory.to_path_buf(), rules.clone());
        rules
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<PathBuf, Option<Arc<Rules>>>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Rules {
    /// Whether the last line that matches `path` ignores it. `None` if no line does.
    fn verdict(&self, path: &Path, is_directory: bool) -> Option<bool> {
        let inside = path.strip_prefix(&self.directory).ok()?;
        let names: Vec<_> = inside.iter().map(|name| name.as_encoded_bytes()).collect();
        let name: &[u8] = names.last()?;
        let inside = names.join(&b'/');
        let matches = |line: &&Line| {
            let text = if line.is_name { name } else { &inside };
            (is_directory || !line.only_directories) && line.pattern.matches(text)
        };
        let last = self.lines.iter().rev().find(matches);
        last.map(|line| line.ignores)
    }
}

impl Line {
    /// `None` for a comment, and for a line that matches nothing.
    fn parse(line: &[u8]) -> Option<Self> {
        if line.starts_with(b"#") {
            return None;
        }
        let line = without_trailing_spaces(line);
        let taken_back = line.strip_prefix(b"!");
        let pattern = taken_back.unwrap_or(line);
        let directory = pattern.strip_suffix(b"/");
        let pattern = directory.unwrap_or(pattern);
        let is_name = !pattern.contains(&b'/');
        let pattern = pattern.strip_prefix(b"/").unwrap_or(pattern);
        if pattern.is_empty() {
            return None;
        }
        Some(Self {
            pattern: Pattern::parse(pattern)?,
            ignores: taken_back.is_none(),
            only_directories: directory.is_some(),
            is_name,
        })
    }
}

/// The lines of a `.gitignore`. Git does not follow one that is a link. Without a file
/// that can be read, more gets checked, not less.
fn read_lines(path: &Path) -> Vec<Line> {
    let contents = match path.symlink_metadata() {
        Ok(found) if found.is_file() => fs::read(path).unwrap_or_default(),
        _ => return Vec::new(),
    };
    let contents = contents.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&contents);
    contents
        .split(|byte| *byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        // To Git, a zero byte ends the line.
        .filter_map(|line| line.split(|byte| *byte == 0).next())
        .filter_map(Line::parse)
        .collect()
}

/// A space at the end counts only with a `\` before it.
fn without_trailing_spaces(line: &[u8]) -> &[u8] {
    let mut end = 0;
    let mut at = 0;
    while at < line.len() {
        let is_escape = line[at] == b'\\';
        at += if is_escape { 2 } else { 1 };
        if is_escape || line[at - 1] != b' ' {
            end = at.min(line.len());
        }
    }
    &line[..end]
}

fn is_repository(directory: &Path) -> bool {
    directory.join(".git").exists()
}

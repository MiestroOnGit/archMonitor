//! The change and the commits before it, for the rules that look at the history.

use super::OldVersion;
use crate::git::git;
use anyhow::Result;
use archmonitor_core::{FileEdit, History, Past};
use std::cell::OnceCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Older commits say little about how the code is built today.
const MOST_COMMITS: &str = "--max-count=2000";
/// Prints `COMMIT` before the files of each commit.
const MARK_COMMITS: &str = "--format=%x01";
const COMMIT: &str = "\u{1}";

#[derive(Debug)]
struct GitHistory {
    working_tree: PathBuf,
    project: PathBuf,
    /// The last commit before the change.
    start: String,
    /// The old rules and the new ones ask for the same.
    past: OnceCell<Result<Past, String>>,
}

impl OldVersion {
    /// The history up to this version. Git runs once a rule reads it.
    pub fn history(&self) -> Result<Rc<dyn History>> {
        Ok(Rc::new(GitHistory {
            working_tree: self.working_tree.clone(),
            project: self.project_directory()?.to_path_buf(),
            start: self.start.clone(),
            past: OnceCell::new(),
        }))
    }
}

impl History for GitHistory {
    fn read(&self) -> Result<&Past, String> {
        let past = || self.past().map_err(|error| format!("{error:#}"));
        self.past.get_or_init(past).as_ref().map_err(String::clone)
    }
}

impl GitHistory {
    fn past(&self) -> Result<Past> {
        Ok(Past {
            project: self.project.clone(),
            change: self.change()?,
            commits: self.commits()?,
        })
    }

    /// The files that differ from the last commit before the change.
    fn change(&self) -> Result<Vec<FileEdit>> {
        let tracked = self.fields(&["diff", "--name-status", &self.start])?;
        let mut change = commits_in(&tracked).pop().unwrap_or_default();
        let new = git(
            &self.working_tree,
            &["ls-files", "-z", "--others", "--exclude-standard"],
        )?;
        let new = String::from_utf8_lossy(&new.stdout);
        let new = new.split_terminator('\0').map(|path| FileEdit {
            path: path.into(),
            moved_from: None,
            is_edited: true,
            is_removed: false,
        });
        change.extend(new);
        Ok(change)
    }

    /// What landed on the branch, the newest first. A merge counts as one commit.
    fn commits(&self) -> Result<Vec<Vec<FileEdit>>> {
        let fields = self.fields(&[
            "log",
            "--first-parent",
            "-m",
            "--name-status",
            MARK_COMMITS,
            MOST_COMMITS,
            &self.start,
        ])?;
        // Nothing stands before the first commit.
        Ok(commits_in(&fields).split_off(1))
    }

    /// What Git prints about files, whatever the settings of the person are.
    fn fields(&self, args: &[&str]) -> Result<Vec<String>> {
        let form = ["-z", "--find-renames", "-l2000", "--no-relative"];
        let args = [&args[..1], &form, &args[1..], &["--"]].concat();
        let output = git(&self.working_tree, &args)?;
        let output = String::from_utf8_lossy(&output.stdout);
        Ok(output.split_terminator('\0').map(str::to_string).collect())
    }
}

/// Read a letter and one or two paths for each file, and a mark before each commit. What
/// stands before the first mark comes first.
fn commits_in(fields: &[String]) -> Vec<Vec<FileEdit>> {
    let mut commits = vec![Vec::new()];
    let mut fields = fields.iter();
    while let Some(field) = fields.next() {
        let how = field.trim_start_matches('\n');
        if how == COMMIT {
            commits.push(Vec::new());
            continue;
        }
        let is_moved = how.starts_with('R');
        let moved_from = is_moved.then(|| fields.next()).flatten().map(PathBuf::from);
        let (Some(path), Some(files)) = (fields.next(), commits.last_mut()) else {
            break;
        };
        files.push(FileEdit {
            path: path.into(),
            moved_from,
            is_edited: how != "R100",
            is_removed: how == "D",
        });
    }
    commits
}

//! What the repository knows about a change and the commits before it.

use std::fmt::Debug;
use std::path::PathBuf;

/// Where the rules about the history of a file read it.
pub trait History: Debug {
    /// Read it, or what was read before. An error is a text for the person who runs the
    /// check.
    fn read(&self) -> Result<&Past, String>;
}

/// A change and the commits before it. All paths are relative to the repository.
#[derive(Clone, Debug, Default)]
pub struct Past {
    /// Where the project lies.
    pub project: PathBuf,
    /// The files of the change.
    pub change: Vec<FileEdit>,
    /// The files of each commit before the change, the newest commit first.
    pub commits: Vec<Vec<FileEdit>>,
}

/// What a commit does to a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEdit {
    pub path: PathBuf,
    /// The path before, if the file moved.
    pub moved_from: Option<PathBuf>,
    /// Whether the text changed. Moving a file alone does not.
    pub is_edited: bool,
    pub is_removed: bool,
}

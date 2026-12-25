use super::CheckOptions;
use std::path::{Path, PathBuf};

/// One version of the code of a project.
pub(super) struct Code<'a> {
    pub(super) root: &'a Path,
    /// The project root as a config names it that writes full paths.
    pub(super) named_root: &'a Path,
    /// Whether a source root that is missing is an error. An old version lacks what
    /// the change or a build adds.
    pub(super) has_all_roots: bool,
    /// Where files are here that have another place in the version of the config,
    /// as pairs of that place and this one.
    pub(super) moved: Vec<(&'a Path, &'a Path)>,
    /// Whether the config is from before the change, and the code from after it.
    pub(super) is_changed: bool,
    /// Whether a file that left its directory takes the settings for it along.
    pub(super) follows_files: bool,
    /// The source roots by the config of the change, if this is for the one before it.
    pub(super) new_roots: Vec<PathBuf>,
}

impl<'a> Code<'a> {
    /// The code as it is now, for its own config.
    pub(super) fn current(options: &'a CheckOptions) -> Self {
        Self {
            root: &options.project_root,
            named_root: &options.project_root,
            has_all_roots: true,
            moved: Vec::new(),
            is_changed: false,
            follows_files: true,
            new_roots: Vec::new(),
        }
    }
}

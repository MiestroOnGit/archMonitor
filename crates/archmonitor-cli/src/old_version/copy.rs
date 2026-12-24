//! Write to the copy, and nowhere else.

use super::places::Places;
use super::OldVersion;
use crate::git::git_with_attributes;
use anyhow::Result;
use archmonitor_core::{CheckOptions, LanguageFrontend};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Besides source files, a check reads settings with these extensions.
const SETTINGS: [&str; 5] = ["json", "mod", "toml", "yaml", "yml"];

impl OldVersion {
    pub(super) fn places(&self, options: &CheckOptions) -> Result<Places> {
        let depth = self.project_directory()?.components().count();
        // Windows has short names and links have others, which Git does not print.
        let as_given = options.project_root.ancestors().nth(depth);
        let roots = [&*self.working_tree, &*self.repository];
        let roots = roots.into_iter().chain(as_given);
        Ok(Places::new(roots, &self.tree()))
    }

    /// The files of the old version at `path`, relative to the repository.
    pub(super) fn files_in_index(&self, path: &Path) -> Result<Vec<PathBuf>> {
        let path = path.to_string_lossy();
        let path = if path.is_empty() { "." } else { &*path };
        let output = self.git(&["ls-files", "-z", "--", &format!(":(literal){path}")])?;
        let output = String::from_utf8_lossy(&output.stdout);
        let paths = output.split('\0').filter(|path| !path.is_empty());
        Ok(paths.map(PathBuf::from).collect())
    }

    /// Write a file to the copy. A link at its place is replaced. One above it can lead
    /// out of the copy, and then the file is left out.
    pub(super) fn write(&self, path: &Path, contents: &[u8]) -> Result<()> {
        let tree = fs::canonicalize(self.tree())?;
        let target = self.tree().join(path);
        let above = target.ancestors().skip(1).find(|path| path.exists());
        let above = above.and_then(|path| fs::canonicalize(path).ok());
        if !above.is_some_and(|above| above.starts_with(&tree)) {
            return Ok(());
        }
        if let Some(directory) = target.parent() {
            fs::create_dir_all(directory)?;
        }
        if is_link(&target) {
            fs::remove_file(&target)?;
        }
        Ok(fs::write(target, contents)?)
    }

    /// Let a link that names the repository by its full path lead to the copy.
    pub(super) fn lead_links_to_copy(&self, places: &Places) -> Result<()> {
        let output = self.git(&["ls-files", "--stage", "-z"])?;
        let output = String::from_utf8_lossy(&output.stdout);
        // Git stores a link as a file of this mode.
        let links = output.split('\0').filter(|line| line.starts_with("120000"));
        for path in links.filter_map(|line| Some(line.split_once('\t')?.1)) {
            let link = self.tree().join(path);
            let Ok(target) = fs::read_link(&link) else {
                continue;
            };
            let old = target.to_string_lossy();
            let new = places.rewrite(&old, false);
            if new != old {
                fs::remove_file(&link)?;
                make_link(Path::new(&new), &link)?;
            }
        }
        Ok(())
    }

    /// Unpack the files that a check reads once more, with the filters that they have in
    /// the working tree. Those of other files can be slow, or download something.
    pub fn apply_filters(&self, frontends: &[Box<dyn LanguageFrontend>]) -> Result<()> {
        let sources = frontends.iter().flat_map(|item| item.file_extensions());
        let read: BTreeSet<&str> = sources.copied().chain(SETTINGS).collect();
        let is_read = |path: &PathBuf| {
            let extension = path.extension().and_then(|it| it.to_str());
            extension.is_some_and(|extension| read.contains(extension))
        };
        let files = self.files_in_index(self.project_directory()?)?;
        let files: Vec<PathBuf> = files.into_iter().filter(is_read).collect();
        let args = ["check-attr", "-z", "--stdin", "filter"];
        let output = self.git_on(&args, &files)?;
        let output = String::from_utf8_lossy(&output.stdout);
        let fields: Vec<&str> = output.split('\0').collect();
        let filtered = fields.as_chunks().0.iter().filter_map(|[path, _, filter]| {
            let has_filter = !matches!(*filter, "unspecified" | "unset" | "set");
            has_filter.then(|| PathBuf::from(path))
        });
        let filtered: Vec<PathBuf> = filtered.collect();
        if !filtered.is_empty() {
            let prefix = self.prefix();
            self.git_on(
                &["checkout-index", "--force", "-z", "--stdin", &prefix],
                &filtered,
            )?;
        }
        Ok(())
    }

    /// Run Git on a list of files, with the attributes of the repository.
    fn git_on(&self, args: &[&str], files: &[PathBuf]) -> Result<std::process::Output> {
        let names = files.iter().map(|path| path.to_string_lossy() + "\0");
        let list = self.directory.path().join("files");
        fs::write(&list, names.collect::<String>())?;
        git_with_attributes(&self.working_tree, args, &self.index(), &list)
    }
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|item| item.is_symlink())
}

#[cfg(unix)]
fn make_link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// Making a link takes a permission here that few have.
#[cfg(not(unix))]
fn make_link(_target: &Path, _link: &Path) -> std::io::Result<()> {
    Ok(())
}

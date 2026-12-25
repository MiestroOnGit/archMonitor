//! Write to the copy, and nowhere else.

use super::places::Places;
use super::OldVersion;
use crate::git::git_with_filters;
use anyhow::Result;
use archmonitor_core::{discover_files, load_config, CheckOptions, LanguageFrontend};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Besides source files and its own configs, a check reads these.
const SETTINGS: [&str; 5] = [
    "Cargo.toml",
    "compile_commands.json",
    "go.mod",
    "jsconfig.json",
    "tsconfig.json",
];

/// Links can lead to each other in a circle.
const MOST_LINKS: usize = 40;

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

    /// Write a file to the copy. A link at its place is replaced. Where one above it
    /// leads out of the copy, the file is left out.
    pub(super) fn write(&self, path: &Path, contents: &[u8]) -> Result<()> {
        let Some(target) = self.behind_links_of_copy(path) else {
            return Ok(());
        };
        if let Some(directory) = target.parent() {
            fs::create_dir_all(directory)?;
        }
        if is_link(&target) {
            fs::remove_file(&target)?;
        }
        Ok(fs::write(target, contents)?)
    }

    /// Where a file in the copy lies. The directory that a link leads to can be missing,
    /// because Git ignores it.
    fn behind_links_of_copy(&self, path: &Path) -> Option<PathBuf> {
        let tree = self.tree();
        let mut path = without_dots(path)?;
        for _ in 0..MOST_LINKS {
            let above: Vec<&Path> = path.ancestors().skip(1).collect();
            let mut from_top = above.into_iter().rev();
            let Some(link) = from_top.find(|above| is_link(&tree.join(above))) else {
                return Some(tree.join(path));
            };
            let target = fs::read_link(tree.join(link)).ok()?;
            let target = link.parent()?.join(target);
            let inside = if target.is_absolute() {
                target.strip_prefix(&tree).ok()?.to_path_buf()
            } else {
                target
            };
            path = without_dots(&inside.join(path.strip_prefix(link).ok()?))?;
        }
        None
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

    /// Unpack the files that a check reads once more, with the filters that they had
    /// before the change. Those of other files can be slow, or download something.
    pub fn apply_filters(
        &mut self,
        options: &CheckOptions,
        frontends: &[Box<dyn LanguageFrontend>],
    ) -> Result<()> {
        let files = self.files_in_index(self.project_directory()?)?;
        let is_setting = |path: &&PathBuf| {
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| SETTINGS.contains(&name) || name.starts_with("archmonitor."))
        };
        let settings: Vec<PathBuf> = files.iter().filter(is_setting).cloned().collect();
        self.filter(&settings)?;
        // The configs say which source files the check reads.
        let has_filter = self.with_filter(&files)?;
        if !has_filter.is_empty() {
            let read = self.source_files(options, frontends)?;
            let sources = has_filter.into_iter().filter(|path| read.contains(path));
            let sources: Vec<PathBuf> = sources.collect();
            self.filter(&sources)?;
            self.filtered = sources;
        }
        Ok(())
    }

    /// The source files in the copy that the old config or the new one covers.
    fn source_files(
        &self,
        options: &CheckOptions,
        frontends: &[Box<dyn LanguageFrontend>],
    ) -> Result<BTreeSet<PathBuf>> {
        let root = self.project_root()?;
        let frontends: Vec<_> = frontends.iter().map(|item| item.as_ref()).collect();
        let configs = [
            load_config(&root, self.config_path().as_deref()),
            load_config(&options.project_root, options.config_path.as_deref()),
        ];
        let mut files = BTreeSet::new();
        // The comparison reports a config that is wrong.
        for mut config in configs.into_iter().flatten() {
            config.make_roots_relative(&options.project_root);
            let had_roots = !config.raw.roots.is_empty();
            config.raw.roots.retain(|it| root.join(it).exists());
            // No roots at all would stand for the whole project.
            if had_roots && config.raw.roots.is_empty() {
                continue;
            }
            let found = discover_files(&root, &config, &frontends);
            let found = found.map(|found| found.files).unwrap_or_default();
            for file in found {
                files.insert(self.project_directory()?.join(file.relative_path));
            }
        }
        Ok(files)
    }

    fn filter(&self, files: &[PathBuf]) -> Result<()> {
        let files = self.with_filter(files)?;
        if !files.is_empty() {
            let prefix = self.prefix();
            let args = ["checkout-index", "--force", "-z", "--stdin", &prefix];
            self.git_on(&args, &files)?;
        }
        Ok(())
    }

    /// Those of the files that have a filter.
    fn with_filter(&self, files: &[PathBuf]) -> Result<Vec<PathBuf>> {
        let args = ["check-attr", "-z", "--stdin", "filter"];
        let output = self.git_on(&args, files)?;
        let output = String::from_utf8_lossy(&output.stdout);
        let fields: Vec<&str> = output.split('\0').collect();
        let filtered = fields.as_chunks().0.iter().filter_map(|[path, _, filter]| {
            let has_filter = !matches!(*filter, "unspecified" | "unset" | "set");
            has_filter.then(|| PathBuf::from(path))
        });
        Ok(filtered.collect())
    }

    /// Run Git on a list of files, with the attributes from before the change.
    fn git_on(&self, args: &[&str], files: &[PathBuf]) -> Result<std::process::Output> {
        let names = files.iter().map(|path| path.to_string_lossy() + "\0");
        let list = self.directory.path().join("files");
        fs::write(&list, names.collect::<String>())?;
        git_with_filters(&self.working_tree, args, &self.index(), &list, &self.start)
    }
}

/// `None` for a path that leads out of the repository.
pub(super) fn without_dots(path: &Path) -> Option<PathBuf> {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if !plain.pop() => return None,
            Component::ParentDir => {}
            part => plain.push(part),
        }
    }
    Some(plain)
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

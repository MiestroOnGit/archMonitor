//! Files that Git ignores are in no commit, and no part of the change. The copy gets
//! those that a check reads, so that both versions have them.

use super::OldVersion;
use crate::git::git;
use anyhow::Result;
use archmonitor_core::{discover_files, load_config, CheckOptions, LanguageFrontend};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Where the C and C++ frontends look for one, relative to the project root.
const COMPILE_COMMANDS: [&str; 2] = ["compile_commands.json", "build/compile_commands.json"];

impl OldVersion {
    pub fn add_ignored_files(
        &self,
        options: &CheckOptions,
        frontends: &[Box<dyn LanguageFrontend>],
    ) -> Result<()> {
        let ignored = self.ignored()?;
        let places = self.places(options)?;
        for path in &ignored {
            for path in self.settings_at(path) {
                self.add_settings(&path, &places);
            }
        }
        // One that Git knows can name the place of the repository as well.
        for path in COMPILE_COMMANDS {
            let path = self.project_directory()?.join(path);
            if self.tree().join(&path).is_file() {
                self.write_settings(&self.tree().join(&path), &path, &places);
            }
        }
        if !ignored.is_empty() {
            self.add_sources(options, frontends, &ignored)?;
        }
        Ok(())
    }

    /// What Git ignores, relative to the repository. A directory stands for all
    /// files in it.
    fn ignored(&self) -> Result<BTreeSet<PathBuf>> {
        let args = [
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ];
        let output = git(&self.working_tree, &args)?;
        let output = String::from_utf8_lossy(&output.stdout);
        let paths = output.split('\0').filter(|path| !path.is_empty());
        Ok(paths.map(PathBuf::from).collect())
    }

    /// The JSON files at `path`, or in it. A build writes a `tsconfig.json` or a
    /// `compile_commands.json` that way.
    fn settings_at(&self, path: &Path) -> Vec<PathBuf> {
        let is_json = |path: &PathBuf| path.extension().is_some_and(|it| it == "json");
        let full = self.working_tree.join(path);
        if !full.is_dir() {
            return Some(path.to_path_buf())
                .filter(is_json)
                .into_iter()
                .collect();
        }
        if path.ends_with("node_modules") {
            return Vec::new();
        }
        let entries = fs::read_dir(full).into_iter().flatten().flatten();
        let paths = entries.map(|entry| path.join(entry.file_name()));
        paths.filter(is_json).collect()
    }

    /// The ways to write the path of the repository, each with that of the copy.
    fn places(&self, options: &CheckOptions) -> Result<BTreeSet<(String, String)>> {
        let depth = self.project_directory()?.components().count();
        // Windows has short names and links have others, which Git does not print.
        let as_given = options.project_root.ancestors().nth(depth);
        let tree = self.tree();
        let roots = [&*self.working_tree, &*self.repository];
        let places = roots
            .into_iter()
            .chain(as_given)
            .flat_map(|root| written_forms(root).into_iter().zip(written_forms(&tree)));
        Ok(places.collect())
    }

    fn add_settings(&self, path: &Path, places: &BTreeSet<(String, String)>) {
        if !self.tree().join(path).exists() {
            self.write_settings(&self.working_tree.join(path), path, places);
        }
    }

    /// Write the settings in `from` to `path` in the copy. A path in them that leads
    /// to the repository leads to the copy then. A file that cannot be read is left
    /// out, as the check does.
    fn write_settings(&self, from: &Path, path: &Path, places: &BTreeSet<(String, String)>) {
        let Ok(mut text) = fs::read_to_string(from) else {
            return;
        };
        // Each place only once, because the copy itself can lie below the repository.
        for (old, new) in places {
            for end in ["/", "\\", "\""] {
                text = text.replace(&format!("{old}{end}"), &format!("{new}{end}"));
            }
        }
        let _ = write(&self.tree().join(path), text.as_bytes());
    }

    /// Add the source files that the check reads although Git ignores them.
    fn add_sources(
        &self,
        options: &CheckOptions,
        frontends: &[Box<dyn LanguageFrontend>],
        ignored: &BTreeSet<PathBuf>,
    ) -> Result<()> {
        let root = &options.project_root;
        let config = load_config(root, options.config_path.as_deref())?;
        let frontends: Vec<_> = frontends.iter().map(|item| item.as_ref()).collect();
        for file in discover_files(root, &config, &frontends)?.files {
            let path = self.project_directory()?.join(&file.relative_path);
            let is_ignored = path.ancestors().any(|path| ignored.contains(path));
            let target = self.tree().join(&path);
            if is_ignored && !target.exists() {
                write(&target, &fs::read(&file.path)?)?;
            }
        }
        Ok(())
    }
}

/// A path as it is, and with the backslashes of Windows as JSON has them.
fn written_forms(path: &Path) -> [String; 2] {
    let path = path.to_string_lossy();
    [path.replace('\\', "/"), path.replace('\\', "\\\\")]
}

fn write(path: &Path, contents: &[u8]) -> Result<()> {
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    Ok(fs::write(path, contents)?)
}

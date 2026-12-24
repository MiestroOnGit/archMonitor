//! The settings of a build, which a frontend reads to resolve imports.

use super::ignored::Ignored;
use super::places::Places;
use super::OldVersion;
use anyhow::Result;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Where the C and C++ frontends look for one, relative to the project root.
const COMPILE_COMMANDS: [&str; 2] = ["compile_commands.json", "build/compile_commands.json"];
/// What the JavaScript and TypeScript frontends look for.
const TSCONFIGS: [&str; 2] = ["tsconfig.json", "jsconfig.json"];

impl OldVersion {
    /// Give the copy the settings that Git ignores, and lead the paths in them to it.
    pub(super) fn add_settings(&self, ignored: &Ignored, places: &Places) -> Result<()> {
        for name in COMPILE_COMMANDS {
            let path = self.project_directory()?.join(name);
            let in_copy = self.tree().join(&path);
            let now = self.working_tree.join(&path);
            if in_copy.is_file() {
                self.write_settings(&in_copy, &path, places)?;
            } else if now.is_file() && ignored.contains(self, &path) {
                self.write_settings(&now, &path, places)?;
            }
        }
        self.add_tsconfigs(ignored, places)
    }

    /// Add the ignored configs that the other ones name, as SvelteKit makes them.
    fn add_tsconfigs(&self, ignored: &Ignored, places: &Places) -> Result<()> {
        let tracked = self.files_in_index(Path::new(""))?;
        let is_config = |path: &PathBuf| TSCONFIGS.iter().any(|name| path.ends_with(name));
        let mut left: Vec<PathBuf> = tracked.into_iter().filter(is_config).collect();
        let own = ignored.paths().flat_map(|path| {
            let inside = TSCONFIGS.iter().map(|name| path.join(name));
            inside.chain([path.clone()])
        });
        left.extend(own.filter(is_config));
        let mut seen = BTreeSet::new();
        while let Some(path) = left.pop() {
            if path.iter().any(|part| part == "node_modules") || !seen.insert(path.clone()) {
                continue;
            }
            let now = self.working_tree.join(&path);
            let is_missing = !self.tree().join(&path).is_file();
            if is_missing && now.is_file() && ignored.contains(self, &path) {
                self.write_settings(&now, &path, places)?;
            }
            let text = fs::read_to_string(self.tree().join(&path)).unwrap_or_default();
            left.extend(named_configs(&path, &text));
        }
        Ok(())
    }

    /// Write the settings in `from` to `path` in the copy. A file that cannot be read
    /// is left out, as the check does.
    fn write_settings(&self, from: &Path, path: &Path, places: &Places) -> Result<()> {
        match fs::read_to_string(from) {
            Ok(text) => self.write(path, places.rewrite_json(&text).as_bytes()),
            Err(_) => Ok(()),
        }
    }
}

/// The files that the config at `path` can name in `extends` or `references`, by any
/// string in it that is a relative path.
fn named_configs(path: &Path, text: &str) -> Vec<PathBuf> {
    let directory = path.parent().unwrap_or(Path::new(""));
    let strings = text.split('"').skip(1).step_by(2);
    let names = strings.filter(|name| name.starts_with('.') && !name.contains('*'));
    let paths = names.filter_map(|name| {
        let path = without_dots(&directory.join(name))?;
        let with_extension = PathBuf::from(format!("{}.json", path.display()));
        Some([path.join(TSCONFIGS[0]), with_extension, path])
    });
    let paths = paths.flatten();
    paths
        .filter(|path| path.extension().is_some_and(|it| it == "json"))
        .collect()
}

/// `None` for a path that leads out of the repository.
fn without_dots(path: &Path) -> Option<PathBuf> {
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

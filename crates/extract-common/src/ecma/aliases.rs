//! The path aliases that apply to one file.

use crate::ecma::paths::{parent_dir, without_dots};
use crate::ecma::references::referenced_configs;
use crate::ecma::tsconfig::{
    map_alias, map_paths, nearest_config, read_compiler_options, CompilerOptions,
};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Reads the configs of a project, once for each directory of its files.
pub struct ConfigReader {
    project_root: PathBuf,
    config_names: &'static [&'static str],
    by_dir: HashMap<PathBuf, Aliases>,
}

impl ConfigReader {
    /// `config_names` are the file names to look for, the preferred one first.
    pub fn new(project_root: &Path, config_names: &'static [&'static str]) -> Self {
        Self {
            project_root: project_root.to_path_buf(),
            config_names,
            by_dir: HashMap::new(),
        }
    }

    /// The aliases for a file. `file` is relative to the project root.
    pub fn aliases_for(&mut self, file: &Path) -> &Aliases {
        let (root, names) = (&self.project_root, self.config_names);
        let read = |dir: &PathBuf| load_aliases(root, dir, names);
        self.by_dir.entry(parent_dir(file)).or_insert_with_key(read)
    }
}

/// What the configs of one file say about module names: its nearest
/// `tsconfig.json` or `jsconfig.json`, and the configs that this one names in
/// `references`, as the root config of a Vite project does.
#[derive(Clone, Debug, Default)]
pub struct Aliases {
    project_root: PathBuf,
    /// Configs in the directory of the file or above it, the nearest first.
    /// `include` and `files` are not read, so each of them may cover the file.
    around: Vec<CompilerOptions>,
    /// Referenced configs in other directories. Their `paths` count where no
    /// config around the file has the alias. Their `baseUrl` does not.
    elsewhere: Vec<CompilerOptions>,
}

impl Aliases {
    /// The project files that the specifier may name, the likeliest first.
    pub fn candidates(&self, specifier: &str) -> Vec<PathBuf> {
        let root = &self.project_root;
        let around = self.around.iter();
        let mut found: Vec<PathBuf> = around
            .flat_map(|options| map_alias(specifier, options, root))
            .collect();
        if !self.around.iter().any(|options| options.names(specifier)) {
            let elsewhere = self.elsewhere.iter();
            found.extend(elsewhere.flat_map(|options| named(specifier, options, root)));
        }
        found
    }

    pub(super) fn suffixes(&self) -> impl Iterator<Item = &str> {
        self.around
            .iter()
            .filter_map(|options| options.module_suffixes.as_ref())
            .flatten()
            .map(String::as_str)
            .filter(|s| !s.is_empty() && !s.contains(['/', '\\']))
    }

    pub(super) fn project_alias(&self, specifier: &str) -> bool {
        self.around
            .iter()
            .chain(&self.elsewhere)
            .find(|options| options.names(specifier))
            .is_some_and(|options| options.project_alias(specifier, &self.project_root))
    }

    /// Whether a `paths` pattern of one of the configs matches the specifier.
    pub fn defines(&self, specifier: &str) -> bool {
        let mut configs = self.around.iter().chain(&self.elsewhere);
        configs.any(|options| options.names(specifier))
    }
}

fn named(specifier: &str, options: &CompilerOptions, project_root: &Path) -> Vec<PathBuf> {
    map_paths(specifier, options, project_root).unwrap_or_default()
}

/// Reads the configs for the files of a directory below the project root.
fn load_aliases(project_root: &Path, dir: &Path, config_names: &[&str]) -> Aliases {
    let file_dir = project_root.join(dir);
    let mut aliases = Aliases {
        project_root: project_root.to_path_buf(),
        ..Aliases::default()
    };
    let Some((config, options)) = nearest_config(project_root, &file_dir, config_names) else {
        return aliases;
    };
    aliases.around.push(options);
    let file_dir = without_dots(&file_dir);
    for path in referenced_configs(&config) {
        let Some(options) = read_compiler_options(&path, project_root) else {
            continue;
        };
        if file_dir.starts_with(&options.config_dir) {
            aliases.around.push(options);
        } else {
            aliases.elsewhere.push(options);
        }
    }
    // The sort keeps the order of configs in one directory, so the config
    // that names the others stays ahead of those beside it.
    let depth = |options: &CompilerOptions| options.config_dir.components().count();
    aliases
        .around
        .sort_by_key(|options| Reverse(depth(options)));
    aliases
}

//! Files that Git ignores are in no commit, and no part of the change. The copy gets
//! those that a check reads, so that both versions have them.

use super::OldVersion;
use crate::git::git;
use anyhow::Result;
use archmonitor_core::{
    discover_files, load_config, CheckOptions, ConfigError, LanguageFrontend, LoadedConfig,
};
use archmonitor_plugin_api::SourceFile;
use std::cell::OnceCell;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

/// What Git ignores, relative to the repository. A directory stands for all files in it.
pub(super) struct Ignored {
    paths: BTreeSet<PathBuf>,
    /// The old names of the files that Git knows by another one now.
    old_names: OnceCell<HashMap<PathBuf, PathBuf>>,
}

impl Ignored {
    fn read(working_tree: &Path) -> Result<Self> {
        let args = [
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "--directory",
            "-z",
        ];
        let output = git(working_tree, &args)?;
        let output = String::from_utf8_lossy(&output.stdout);
        let paths = output.split('\0').filter(|path| !path.is_empty());
        Ok(Self {
            paths: paths.map(PathBuf::from).collect(),
            old_names: OnceCell::new(),
        })
    }

    pub(super) fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.paths.iter()
    }

    /// Whether Git ignores the file. A link that Git knows can lead to such a file.
    pub(super) fn contains(&self, old: &OldVersion, path: &Path) -> bool {
        self.names(path) || old.behind_links(path).is_some_and(|path| self.names(&path))
    }

    fn names(&self, path: &Path) -> bool {
        path.ancestors().any(|path| self.paths.contains(path))
    }

    /// What the old version calls a file that Git knows.
    fn old_name(&self, old: &OldVersion, path: &Path) -> PathBuf {
        let old_names = self.old_names.get_or_init(|| {
            let renames = old.renames_in_repository().unwrap_or_default();
            renames.into_iter().map(|(old, new)| (new, old)).collect()
        });
        let name = old_names.get(path).map(PathBuf::as_path);
        name.unwrap_or(path).to_path_buf()
    }
}

impl OldVersion {
    pub fn add_ignored_files(
        &mut self,
        options: &CheckOptions,
        frontends: &[Box<dyn LanguageFrontend>],
    ) -> Result<()> {
        let ignored = Ignored::read(&self.working_tree)?;
        let places = self.places(options)?;
        self.lead_links_to_copy(&places)?;
        self.add_settings(&ignored, &places)?;
        if !ignored.paths.is_empty() {
            self.add_sources(options, frontends, &ignored)?;
        }
        Ok(())
    }

    /// Add the source files that the check reads although Git ignores them, by the
    /// config from before the change or by the one of the change.
    fn add_sources(
        &self,
        options: &CheckOptions,
        frontends: &[Box<dyn LanguageFrontend>],
        ignored: &Ignored,
    ) -> Result<()> {
        let root = &options.project_root;
        let config = load_config(root, options.config_path.as_deref())?;
        let old_config = self.config_for(root)?;
        let is_same = |old: &LoadedConfig| {
            old.raw == config.raw && old.exclude_patterns == config.exclude_patterns
        };
        let old_config = old_config.filter(|old| !is_same(old));
        let frontends: Vec<_> = frontends.iter().map(|item| item.as_ref()).collect();
        let mut files = discover_files(root, &config, &frontends)?.files;
        // The old config does not exclude a nested one that the change adds.
        let by_old_config = old_config.map(|config| discover_files(root, &config, &frontends));
        if let Some(Ok(found)) = by_old_config {
            files.extend(found.files);
        }
        for file in files {
            self.add_source(&file, ignored)?;
        }
        Ok(())
    }

    fn add_source(&self, file: &SourceFile, ignored: &Ignored) -> Result<()> {
        let path = self.project_directory()?.join(&file.relative_path);
        if !ignored.contains(self, &path) {
            return Ok(());
        }
        let behind = self.behind_links(&path);
        if let Some(behind) = behind.as_ref().filter(|behind| !ignored.names(behind)) {
            // An ignored link to code that Git knows. The change can have edited that, or
            // given it another name.
            let old = self.tree().join(ignored.old_name(self, behind));
            if old.is_file() && !self.tree().join(&path).exists() {
                self.write(&path, &fs::read(old)?)?;
            }
            return Ok(());
        }
        // The copy can have a link that leads to the file, but not one that Git ignores.
        for path in behind.into_iter().chain([path]) {
            if !self.tree().join(&path).exists() {
                self.write(&path, &fs::read(&file.path)?)?;
            }
        }
        Ok(())
    }

    /// The config from before the change, for the roots that the code at `now` still
    /// has. `None` if there is nothing to read.
    fn config_for(&self, now: &Path) -> Result<Option<LoadedConfig>> {
        let mut config = match load_config(&self.project_root()?, self.config_path().as_deref()) {
            Ok(config) => config,
            // The comparison reports a config that is wrong.
            Err(ConfigError::NotFound(_) | ConfigError::Io { .. }) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let had_roots = !config.raw.roots.is_empty();
        config.raw.roots.retain(|root| now.join(root).exists());
        Ok((config.raw.roots.is_empty() != had_roots).then_some(config))
    }

    /// The file that `path` leads to, if that is in the repository too.
    fn behind_links(&self, path: &Path) -> Option<PathBuf> {
        let file = fs::canonicalize(self.working_tree.join(path)).ok()?;
        let inside = file.strip_prefix(&self.repository).ok()?;
        Some(inside.to_path_buf())
    }
}

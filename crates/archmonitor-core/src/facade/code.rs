use super::CheckOptions;
use crate::config::{ConfigError, LoadedConfig};
use crate::discovery::{discover_with_configs_of, ConfigSource, DiscoveryResult};
use archmonitor_plugin_api::{slash_path, LanguageFrontend, SourceFile};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// One version of the code of a project.
pub(super) struct Code<'a> {
    pub(super) root: &'a Path,
    /// Whether a source root that is missing is an error. An old version lacks what
    /// the change or a build adds.
    pub(super) has_all_roots: bool,
    /// Where files are here that have another place in the version of the config,
    /// as pairs of that place and this one.
    pub(super) moved: Vec<(&'a Path, &'a Path)>,
}

/// A source root that has another place here.
struct MovedRoot {
    root: PathBuf,
    /// The places that its files went to, the one with the most files first.
    places: Vec<PathBuf>,
    /// Whether nothing is left at the old place.
    is_gone: bool,
}

impl<'a> Code<'a> {
    /// The code as it is now, for its own config.
    pub(super) fn current(options: &'a CheckOptions) -> Self {
        Self {
            root: &options.project_root,
            has_all_roots: true,
            moved: Vec::new(),
        }
    }

    /// Find the files that `config` covers, where `config_root` is the version of the
    /// config. It names the moved roots as this version does then.
    pub(super) fn discover(
        &self,
        config: &mut LoadedConfig,
        config_root: &Path,
        frontends: &[&dyn LanguageFrontend],
    ) -> Result<DiscoveryResult, ConfigError> {
        let original = config.clone();
        let moved = self.moved_roots(config, config_root);
        for root in &moved {
            root.rename_in(config);
        }
        let places = |directory: &Path| {
            let directory = slash_path(directory);
            let mut names = moved.iter().filter_map(|root| root.names(&directory));
            let names = names.next().unwrap_or_else(|| vec![directory.clone()]);
            names.into_iter().map(PathBuf::from).collect()
        };
        let configs = ConfigSource {
            root: config_root,
            places: &places,
        };
        let has_all_roots = self.has_all_roots;
        let mut discovery =
            discover_with_configs_of(&configs, self.root, config, has_all_roots, frontends)?;
        if !moved.is_empty() {
            let is_covered =
                |file: &SourceFile| self.is_covered(file, &original, &moved, config_root);
            discovery.files.retain(is_covered);
        }
        Ok(discovery)
    }

    /// The roots of a config that have another place here than in `config_root`, where
    /// the version of the config is.
    fn moved_roots(&self, config: &LoadedConfig, config_root: &Path) -> Vec<MovedRoot> {
        let roots = config.raw.roots.iter().map(|root| plain(Path::new(root)));
        let roots: Vec<PathBuf> = roots.collect();
        let moved = roots.iter().map(|root| {
            let is_gone = !has_files(&self.root.join(root));
            let is_there = |place: &Path| roots.iter().any(|root| place.starts_with(root));
            let mut places = self.places_of(root);
            // A file that moves between two directories does not move the root.
            places.retain(|place| {
                !is_there(place) && (is_gone || !has_files(&config_root.join(place)))
            });
            MovedRoot {
                root: root.clone(),
                places,
                is_gone,
            }
        });
        moved.filter(|moved| !moved.places.is_empty()).collect()
    }

    /// `lib` for `src`, if `src/api/a.py` is `lib/api/a.py` here.
    fn places_of(&self, root: &Path) -> Vec<PathBuf> {
        let mut places: BTreeMap<PathBuf, usize> = BTreeMap::new();
        for (there, here) in &self.moved {
            let Ok(inside) = there.strip_prefix(root) else {
                continue;
            };
            let depth = inside.components().count();
            let place = here.ancestors().nth(depth);
            let place = place.filter(|place| here.ends_with(inside) && *place != root);
            if let Some(place) = place {
                *places.entry(place.to_path_buf()).or_default() += 1;
            }
        }
        let mut places: Vec<_> = places.into_iter().collect();
        places.sort_by_key(|(_, files)| std::cmp::Reverse(*files));
        places.into_iter().map(|(place, _)| place).collect()
    }

    /// Whether a file at the new place of a root belongs to that root. The place can
    /// hold other files, which the config did not cover before either.
    fn is_covered(
        &self,
        file: &SourceFile,
        config: &LoadedConfig,
        moved: &[MovedRoot],
        config_root: &Path,
    ) -> bool {
        let path = &file.relative_path;
        let mut old_roots = config.raw.roots.iter().map(|root| plain(Path::new(root)));
        if old_roots.any(|root| path.starts_with(root)) {
            return true;
        }
        moved.iter().any(|moved| {
            let is_from_root =
                |(there, here): &(&Path, &Path)| here == path && there.starts_with(&moved.root);
            if self.moved.iter().any(is_from_root) {
                return true;
            }
            let place = moved.places.iter().position(|it| path.starts_with(it));
            let is_new = !config_root.join(path).exists();
            place.is_some_and(|at| {
                is_new && (at == 0 || !has_files(&config_root.join(&moved.places[at])))
            })
        })
    }
}

impl MovedRoot {
    /// Let a config name the places as it names the root.
    fn rename_in(&self, config: &mut LoadedConfig) {
        let roots = std::mem::take(&mut config.raw.roots);
        let names = |pattern: &str| self.names(pattern);
        config.raw.map_names(&names);
        config.raw.roots = roots;
        let places = self.places.iter().map(|place| match slash_path(place) {
            place if place.is_empty() => ".".to_string(),
            place => place,
        });
        config.raw.roots.extend(places);
        let patterns = std::mem::take(&mut config.exclude_patterns);
        let patterns = patterns.into_iter();
        config.exclude_patterns = patterns
            .flat_map(|pattern| self.names(&pattern).unwrap_or_else(|| vec![pattern]))
            .collect();
    }

    /// Where a path or a pattern below the root leads here. `None` if it does not name
    /// the root.
    fn names(&self, pattern: &str) -> Option<Vec<String>> {
        let root = slash_path(&self.root);
        let inside = pattern.strip_prefix(&root)?;
        if root.is_empty() || !(inside.is_empty() || inside.starts_with('/')) {
            return None;
        }
        let places = self.places.iter().map(|place| slash_path(place) + inside);
        let mut names: Vec<String> = places
            .map(|name| name.trim_start_matches('/').to_string())
            .filter(|name| !name.is_empty())
            .collect();
        if !self.is_gone || names.is_empty() {
            names.push(pattern.to_string());
        }
        Some(names)
    }
}

/// Git can leave an empty directory behind.
fn has_files(path: &Path) -> bool {
    let Ok(entries) = fs::read_dir(path) else {
        return path.exists();
    };
    entries.flatten().any(|entry| has_files(&entry.path()))
}

/// `src` for `./src`.
fn plain(path: &Path) -> PathBuf {
    let parts = path.components();
    parts.filter(|part| *part != Component::CurDir).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_root_goes_by_its_new_names() {
        let moved = [
            ("src/api/a.py", "lib/api/a.py"),
            ("src/b.py", "lib/b.py"),
            ("src/c.py", "tools/c.py"),
            ("src/d.py", "other/e.py"),
        ];
        let moved = moved.map(|(there, here)| (Path::new(there), Path::new(here)));
        let code = Code {
            root: Path::new("no-such-directory"),
            has_all_roots: false,
            moved: moved.to_vec(),
        };
        let places = |root: &str| code.places_of(Path::new(root));
        assert_eq!(places("src"), [Path::new("lib"), Path::new("tools")]);
        assert_eq!(places("src/api"), [Path::new("lib/api")]);
        assert!(places("other").is_empty());
    }

    #[test]
    fn patterns_follow_the_root() {
        let mut moved = MovedRoot {
            root: "src".into(),
            places: vec!["lib".into()],
            is_gone: true,
        };
        assert_eq!(moved.names("src/api/**").unwrap(), ["lib/api/**"]);
        assert_eq!(moved.names("srcs/api"), None);
        moved.is_gone = false;
        assert_eq!(moved.names("src").unwrap(), ["lib", "src"]);
        moved.places = vec!["".into()];
        assert_eq!(moved.names("src/api").unwrap(), ["api", "src/api"]);
    }
}

//! Let a config name the directories of another version of the code, which can have
//! moved.

use super::code::Code;
use crate::config::{ConfigError, LoadedConfig};
use crate::discovery::{discover_with_configs_of, ConfigSource, DiscoveryResult};
use archmonitor_plugin_api::{slash_path, LanguageFrontend};
use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

impl Code<'_> {
    /// Find the files that `config` covers, where `config_root` is the version of the
    /// config. It names the moved directories as this version does then.
    pub(super) fn discover(
        &self,
        config: &mut LoadedConfig,
        config_root: &Path,
        frontends: &[&dyn LanguageFrontend],
    ) -> Result<DiscoveryResult, ConfigError> {
        let original = config.clone();
        let moves = Moves::new(self, config, config_root);
        if !self.moved.is_empty() {
            moves.rename_in(config);
        }
        let places = |directory: &Path| -> Vec<PathBuf> { moves.of_directory(directory) };
        let configs = ConfigSource {
            root: config_root,
            config: &original,
            places: &places,
        };
        let has_all_roots = self.has_all_roots;
        let mut discovery =
            discover_with_configs_of(&configs, self.root, config, has_all_roots, frontends)?;
        if self.is_changed {
            let files = &mut discovery.files;
            files.retain(|file| moves.is_covered(&file.relative_path));
        }
        Ok(discovery)
    }
}

struct Moves<'a> {
    code: &'a Code<'a>,
    config_root: &'a Path,
    /// The source roots as the config names them.
    roots: Vec<PathBuf>,
    /// The answers of `places_of`, because a config names few directories many times.
    known: RefCell<BTreeMap<PathBuf, Vec<PathBuf>>>,
}

impl<'a> Moves<'a> {
    fn new(code: &'a Code<'a>, config: &LoadedConfig, config_root: &'a Path) -> Self {
        let roots = config.raw.roots.iter().map(|root| plain(Path::new(root)));
        Self {
            code,
            config_root,
            roots: roots.collect(),
            known: RefCell::default(),
        }
    }

    fn rename_in(&self, config: &mut LoadedConfig) {
        let roots = std::mem::take(&mut config.raw.roots);
        config.raw.map_names(&|name| self.names(name));
        for root in roots {
            let names = self.names(&root).unwrap_or_else(|| vec![root]);
            config.raw.roots.extend(names);
        }
        let patterns = std::mem::take(&mut config.exclude_patterns).into_iter();
        config.exclude_patterns = patterns
            .flat_map(|pattern| self.names(&pattern).unwrap_or_else(|| vec![pattern]))
            .collect();
    }

    fn of_directory(&self, directory: &Path) -> Vec<PathBuf> {
        match self.names(&slash_path(directory)) {
            Some(names) => names.into_iter().map(PathBuf::from).collect(),
            None => vec![directory.to_path_buf()],
        }
    }

    /// The names here of a path or a pattern, by the closest directory in it that has
    /// moved. `None` if it did not move.
    fn names(&self, pattern: &str) -> Option<Vec<String>> {
        // `**/src/gen/**` can name a directory from the project root, too.
        let path = pattern.strip_prefix("**/").unwrap_or(pattern);
        let before = &pattern[..pattern.len() - path.len()];
        let path = path.strip_prefix("./").unwrap_or(path);
        let end = path.find(['*', '?', '[', '{']).unwrap_or(path.len());
        let slashes = path[..end].match_indices('/').map(|(index, _)| index);
        let mut ends: Vec<usize> = slashes.filter(|index| *index > 0).collect();
        if end == path.len() && !path.ends_with('/') {
            ends.push(end);
        }
        let moved = ends.into_iter().rev().find_map(|end| {
            let places = self.places_of(Path::new(&path[..end]));
            (!places.is_empty()).then_some((places, &path[end..]))
        });
        let (places, inside) = moved?;
        let mut names: Vec<String> = Vec::new();
        for place in places {
            let name = slash_path(&place) + inside;
            let name = name.trim_start_matches('/');
            names.push(match name {
                "" => ".".to_string(),
                name => format!("{before}{name}"),
            });
        }
        // The code from before the change can have both.
        names.extend((!self.code.is_changed).then(|| pattern.to_string()));
        Some(names)
    }

    /// Where a directory is here. None if it did not move.
    fn places_of(&self, directory: &Path) -> Vec<PathBuf> {
        if let Some(places) = self.known.borrow().get(directory) {
            return places.clone();
        }
        let mut places = self.places_by_files(directory);
        if self.code.is_changed {
            // A file that leaves a directory does not move it, nor does a smaller part.
            let has_moved = !self.is_in_both(directory);
            places.retain(|place| has_moved && !place.starts_with(directory));
            places.truncate(1);
        } else {
            let is_in_root = |place: &Path| self.roots.iter().any(|root| place.starts_with(root));
            places.retain(|place| !is_in_root(place) && !self.is_in_both(place));
        }
        let mut known = self.known.borrow_mut();
        known.insert(directory.to_path_buf(), places.clone());
        places
    }

    /// `lib` for `src`, if `src/api/a.py` is `lib/api/a.py` here. The place with the
    /// most files comes first.
    fn places_by_files(&self, directory: &Path) -> Vec<PathBuf> {
        let mut places: BTreeMap<PathBuf, usize> = BTreeMap::new();
        for (there, here) in &self.code.moved {
            let Ok(inside) = there.strip_prefix(directory) else {
                continue;
            };
            let place = here.ancestors().nth(inside.components().count());
            let is_same = inside.as_os_str().is_empty() || here.ends_with(inside);
            if let Some(place) = place.filter(|place| is_same && *place != directory) {
                *places.entry(place.to_path_buf()).or_default() += 1;
            }
        }
        let mut places: Vec<_> = places.into_iter().collect();
        places.sort_by_key(|(_, files)| Reverse(*files));
        places.into_iter().map(|(place, _)| place).collect()
    }

    /// Whether a file in the directory is at the same place in both versions.
    fn is_in_both(&self, directory: &Path) -> bool {
        let (there, here) = (self.config_root, self.code.root);
        has_file(&there.join(directory), &|file| {
            let inside = file.strip_prefix(there);
            inside.is_ok_and(|inside| here.join(inside).exists())
        })
    }

    /// Whether the config covers a file. The new place of a root can hold other files,
    /// which the config did not cover before either.
    fn is_covered(&self, file: &Path) -> bool {
        let new_roots = self.roots.iter().filter_map(|root| {
            let place = self.places_of(root).into_iter().next()?;
            Some((root, place))
        });
        let new_roots: Vec<(&PathBuf, PathBuf)> = new_roots.collect();
        let is_moved = |root: &PathBuf| new_roots.iter().any(|(moved, _)| *moved == root);
        let mut roots = self.roots.iter();
        if self.roots.is_empty() || roots.any(|root| !is_moved(root) && file.starts_with(root)) {
            return true;
        }
        let from = self.code.moved.iter().find(|(_, here)| *here == file);
        if let Some((from, _)) = from {
            return self.roots.iter().any(|root| from.starts_with(root));
        }
        new_roots
            .iter()
            .any(|(root, place)| self.is_new_in(file, root, place))
    }

    /// Whether a new file belongs to a root that moved to `place`.
    fn is_new_in(&self, file: &Path, root: &Path, place: &Path) -> bool {
        let Ok(inside) = file.strip_prefix(place) else {
            return false;
        };
        if self.config_root.join(file).exists() {
            return false;
        }
        // A directory that was there before has parts that do not come from the root.
        let was_there = has_file(&self.config_root.join(place), &|_| true);
        let part = inside.components().next();
        let comes_from_root =
            part.is_some_and(|part| self.config_root.join(root).join(part).exists());
        !was_there
            || comes_from_root
            || (inside.components().count() == 1 && place.parent().is_some())
    }
}

/// Whether one of the files at `path` is `wanted`.
fn has_file(path: &Path, wanted: &dyn Fn(&Path) -> bool) -> bool {
    if fs::symlink_metadata(path).is_ok_and(|item| !item.is_dir()) {
        return wanted(path);
    }
    let entries = fs::read_dir(path).into_iter().flatten().flatten();
    let mut paths = entries.map(|entry| entry.path());
    paths.any(|path| !path.ends_with(".git") && has_file(&path, wanted))
}

/// `src` for `./src`.
fn plain(path: &Path) -> PathBuf {
    let parts = path.components();
    parts.filter(|part| *part != Component::CurDir).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(moved: &[(&'static str, &'static str)], is_changed: bool) -> Code<'static> {
        let moved = moved.iter();
        Code {
            root: Path::new("no-such-directory"),
            has_all_roots: false,
            moved: moved
                .map(|(there, here)| (Path::new(*there), Path::new(*here)))
                .collect(),
            is_changed,
        }
    }

    fn names(code: &Code, pattern: &str) -> Option<Vec<String>> {
        let moves = Moves {
            code,
            config_root: Path::new("no-such-directory-either"),
            roots: vec!["src".into()],
            known: RefCell::default(),
        };
        moves.names(pattern)
    }

    #[test]
    fn a_config_follows_the_directories_that_moved() {
        let code = code(
            &[
                ("web/src/api/a.py", "ui/lib/api/a.py"),
                ("web/src/b.py", "ui/lib/b.py"),
                ("web/src/c.py", "tools/c.py"),
                ("web/src/gen/d.py", "ui/lib/made/d.py"),
                ("web/docs/e.py", "ui/docs/e.py"),
            ],
            true,
        );
        for (old, new) in [
            ("web/src", "ui/lib"),
            ("./web/src", "ui/lib"),
            ("web/src/**", "ui/lib/**"),
            ("**/web/src/**", "**/ui/lib/**"),
            ("web/src/api/a*.py", "ui/lib/api/a*.py"),
            ("web/src/gen", "ui/lib/made"),
            ("web/docs", "ui/docs"),
            ("web", "ui"),
        ] {
            assert_eq!(names(&code, old), Some(vec![new.to_string()]), "{old}");
        }
        for other in ["webs/src", "**/*.py", "domain", "src"] {
            assert_eq!(names(&code, other), None, "{other}");
        }
    }

    #[test]
    fn the_code_from_before_can_have_both_places() {
        let code = code(&[("src/api/a.py", "old/api/a.py")], false);
        let both = ["old/api", "src/api"].map(str::to_string).to_vec();
        assert_eq!(names(&code, "src/api"), Some(both));
        let code = super::tests::code(&[("src/a.py", "a.py")], false);
        let both = [".", "src"].map(str::to_string).to_vec();
        assert_eq!(names(&code, "src"), Some(both));
    }
}

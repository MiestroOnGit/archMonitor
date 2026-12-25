//! Files that move in or out of a directory which itself stays. To judge the old code by
//! the config of the change, each such file gets the settings of its new place.

use super::Moves;
use crate::config::{FilesIn, LoadedConfig, RuleValue};
use crate::discovery::{compile_globs, path_excluded, Place};
use crate::policy_paths::{compile_path_globs, glob_matches_path};
use archmonitor_plugin_api::slash_path;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

type Rules = BTreeMap<String, RuleValue>;

impl Moves<'_> {
    /// Let each path setting of `config` cover the files that it covered in the version
    /// of the config. `original` has the names there.
    pub(super) fn name_files_in(&self, config: &mut LoadedConfig, original: &LoadedConfig) {
        // The check reports a glob that does not compile.
        if let (Ok(before), Ok(now)) = (compile_globs(original), compile_globs(config)) {
            let covered = |file: &Path, origin: &Path| {
                path_excluded(origin, &before) && !path_excluded(file, &now)
            };
            config.exclude_patterns.extend(self.names_of_files(covered));
        }
        self.name_files_in_rules(&mut config.raw.rules, &original.raw.rules);
        let overrides = config.raw.overrides.iter_mut();
        for (item, original) in overrides.zip(&original.raw.overrides) {
            item.except = self.files_from_elsewhere(&item.paths, &original.paths);
            self.add_files(Some(&mut item.paths), Some(&original.paths));
            self.name_files_in_rules(&mut item.rules, &original.rules);
        }
    }

    fn name_files_in_rules(&self, rules: &mut Rules, original: &Rules) {
        for (id, rule) in rules {
            let (RuleValue::Table(rule), Some(RuleValue::Table(original))) =
                (rule, original.get(id))
            else {
                continue;
            };
            self.add_files(rule.exclude.as_mut(), original.exclude.as_deref());
            self.add_files(rule.test_paths.as_mut(), original.test_paths.as_deref());
        }
    }

    fn add_files(&self, paths: Option<&mut Vec<String>>, original: Option<&[String]>) {
        let (Some(paths), Some(original)) = (paths, original) else {
            return;
        };
        if original.is_empty() {
            return;
        }
        let (Ok(before), Ok(now)) = (compile_path_globs(original), compile_path_globs(paths))
        else {
            return;
        };
        paths.extend(self.names_of_files(|file, origin| {
            glob_matches_path(&before, &slash_path(origin))
                && !glob_matches_path(&now, &slash_path(file))
        }));
    }

    /// The moved files that `paths` covers only because it follows a directory to where
    /// they went as well.
    fn files_from_elsewhere(&self, paths: &[String], original: &[String]) -> BTreeSet<PathBuf> {
        let (Ok(before), Ok(now)) = (compile_path_globs(original), compile_path_globs(paths))
        else {
            return BTreeSet::new();
        };
        let was_covered = |path: &Path| glob_matches_path(&before, &slash_path(path));
        let moved = self.origins.iter();
        let moved = moved.filter(|(file, origin)| {
            glob_matches_path(&now, &slash_path(file)) && !was_covered(origin) && !was_covered(file)
        });
        moved.map(|(file, _)| file.to_path_buf()).collect()
    }

    /// Patterns for the moved files that are `wanted`, by the place here and the other.
    fn names_of_files(&self, wanted: impl Fn(&Path, &Path) -> bool) -> Vec<String> {
        let moved = self.origins.iter();
        let moved = moved.filter(|(file, origin)| wanted(file, origin));
        moved.map(|(file, _)| pattern_for(file)).collect()
    }

    /// Where a config in `directory` applies here: in the places of the directory, and for
    /// the old code to each file that the change moves into it.
    pub(super) fn places_of_config(&self, directory: &Path) -> Vec<Place> {
        let directories = self.of_directory(directory);
        if self.code.is_changed {
            let whole = directories.into_iter().map(|directory| Place {
                directory,
                files: FilesIn::All,
            });
            return whole.collect();
        }
        let mut files: BTreeMap<PathBuf, BTreeSet<PathBuf>> = BTreeMap::new();
        // A place of the directory can hold files that were never in it.
        let from_elsewhere = self.origins.iter().filter(|(file, origin)| {
            !origin.starts_with(directory) && !file.starts_with(directory)
        });
        let from_elsewhere: BTreeSet<PathBuf> =
            from_elsewhere.map(|(file, _)| file.to_path_buf()).collect();
        for (file, origin) in &self.origins {
            let Ok(inside) = origin.strip_prefix(directory) else {
                continue;
            };
            if directories.iter().any(|place| file.starts_with(place)) {
                continue;
            }
            let levels = if file.ends_with(inside) {
                inside.components().count()
            } else {
                1
            };
            let place = file.ancestors().nth(levels).unwrap_or(Path::new(""));
            let files = files.entry(place.to_path_buf()).or_default();
            files.insert(file.to_path_buf());
        }
        let whole = directories.into_iter().map(|directory| Place {
            directory,
            files: FilesIn::AllBut(from_elsewhere.clone()),
        });
        let single = files.into_iter().map(|(directory, files)| Place {
            directory,
            files: FilesIn::Only(files),
        });
        whole.chain(single).collect()
    }
}

/// A pattern for this file only. One without a wildcard would also cover a file of the
/// same name in other directories.
fn pattern_for(file: &Path) -> String {
    let mut pattern = globset::escape(&slash_path(file));
    if !pattern.contains('[') {
        if let Some(last) = pattern.pop() {
            pattern.push_str(&format!("[{last}]"));
        }
    }
    pattern
}

#[cfg(test)]
mod tests {
    use super::pattern_for;
    use std::path::Path;

    #[test]
    fn a_pattern_names_one_file() {
        assert_eq!(pattern_for(Path::new("lib/a.py")), "lib/a.p[y]");
        assert_eq!(pattern_for(Path::new("app/[id].ts")), "app/[[]id[]].ts");
    }
}

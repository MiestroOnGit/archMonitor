//! tsconfig/jsconfig compiler options and path-alias mapping.

use crate::ecma::paths::{is_bare_specifier, looks_like_framework_alias, without_dots};
use archmonitor_plugin_api::read_jsonc;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct CompilerOptions {
    /// `baseUrl`, joined to the directory of the config that sets it.
    pub base_url: Option<PathBuf>,
    pub paths: BTreeMap<String, Vec<String>>,
    pub module_suffixes: Option<Vec<String>>,
    /// The directory of the config that declares `paths`. Without a `baseUrl`,
    /// the targets start here, also in a config that inherits them.
    pub paths_dir: PathBuf,
    /// The directory of the config itself.
    pub config_dir: PathBuf,
}

impl CompilerOptions {
    /// A catch-all path is also tried for dependencies from npm. Only a
    /// specific mapping entirely inside the source tree establishes locality.
    pub(super) fn project_alias(&self, specifier: &str, root: &Path) -> bool {
        let patterns = self
            .paths
            .iter()
            .filter(|(key, _)| match_pattern(key, specifier).is_some());
        let Some((key, targets)) = patterns.max_by_key(|(key, _)| key.len()) else {
            return false;
        };
        if key == "*" {
            return false;
        }
        let Some((_, paths)) = map_pattern(key, targets, specifier, self, root) else {
            return false;
        };
        paths.len() == targets.len()
            && paths
                .iter()
                .all(|path| super::workspace::project_path(path))
    }

    /// Whether a `paths` pattern matches the specifier.
    pub fn names(&self, specifier: &str) -> bool {
        let mut patterns = self.paths.keys();
        patterns.any(|pattern| match_pattern(pattern, specifier).is_some())
    }
}

/// The first config in the directory of the file or above it, up to the
/// project root, and the path of that config.
pub fn nearest_config(
    project_root: &Path,
    file_dir: &Path,
    config_names: &[&str],
) -> Option<(PathBuf, CompilerOptions)> {
    let mut dir = file_dir.to_path_buf();
    loop {
        if let Some(found) = read_first_config(&dir, project_root, config_names) {
            return Some(found);
        }
        if dir == project_root || !dir.starts_with(project_root) {
            break;
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn read_first_config(
    dir: &Path,
    project_root: &Path,
    config_names: &[&str],
) -> Option<(PathBuf, CompilerOptions)> {
    for name in config_names {
        if let Some(options) = read_named_config(dir, name, project_root) {
            return Some((dir.join(name), options));
        }
    }
    None
}

fn read_named_config(dir: &Path, name: &str, project_root: &Path) -> Option<CompilerOptions> {
    let candidate = dir.join(name);
    if !candidate.is_file() {
        return None;
    }
    read_compiler_options(&candidate, project_root)
}

pub fn read_compiler_options(config_path: &Path, project_root: &Path) -> Option<CompilerOptions> {
    let mut visited = HashSet::new();
    read_compiler_options_inner(config_path, project_root, &mut visited)
}

fn read_compiler_options_inner(
    config_path: &Path,
    project_root: &Path,
    visited: &mut HashSet<PathBuf>,
) -> Option<CompilerOptions> {
    let canonical = config_path
        .canonicalize()
        .unwrap_or_else(|_| config_path.to_path_buf());
    if !visited.insert(canonical) {
        return None;
    }
    let value = read_jsonc(config_path)?;
    let config_dir = without_dots(config_path.parent().unwrap_or(project_root));
    let mut merged = CompilerOptions {
        paths_dir: config_dir.clone(),
        ..CompilerOptions::default()
    };
    apply_extends(&value, &config_dir, project_root, visited, &mut merged);
    apply_compiler_options(&value, &config_dir, &mut merged);
    merged.config_dir = config_dir;
    Some(merged)
}

fn apply_extends(
    value: &Value,
    config_dir: &Path,
    project_root: &Path,
    visited: &mut HashSet<PathBuf>,
    merged: &mut CompilerOptions,
) {
    let Some(extends) = value.get("extends") else {
        return;
    };
    for parent in extends_parents(extends) {
        merge_parent_config(&parent, config_dir, project_root, visited, merged);
    }
}

fn extends_parents(extends: &Value) -> Vec<String> {
    match extends {
        Value::String(path) => vec![path.clone()],
        Value::Array(items) => items
            .iter()
            .filter_map(|item| item.as_str().map(ToOwned::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

fn merge_parent_config(
    parent: &str,
    config_dir: &Path,
    project_root: &Path,
    visited: &mut HashSet<PathBuf>,
    merged: &mut CompilerOptions,
) {
    let parent_path = resolve_extends_path(config_dir, parent);
    let Some(parent_options) = read_compiler_options_inner(&parent_path, project_root, visited)
    else {
        return;
    };
    if parent_options.base_url.is_some() {
        merged.base_url = parent_options.base_url;
    }
    if parent_options.module_suffixes.is_some() {
        merged.module_suffixes = parent_options.module_suffixes;
    }
    if !parent_options.paths.is_empty() {
        merged.paths = parent_options.paths;
        merged.paths_dir = parent_options.paths_dir;
    }
}

fn apply_compiler_options(value: &Value, config_dir: &Path, merged: &mut CompilerOptions) {
    let Some(options) = value.get("compilerOptions") else {
        return;
    };
    if let Some(base_url) = options.get("baseUrl").and_then(Value::as_str) {
        merged.base_url = Some(config_dir.join(base_url));
    }
    if let Some(suffixes) = options.get("moduleSuffixes").and_then(Value::as_array) {
        merged.module_suffixes = Some(
            suffixes
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect(),
        );
    }
    if let Some(paths) = options.get("paths").and_then(Value::as_object) {
        merged.paths = parse_paths_map(paths);
        merged.paths_dir = config_dir.to_path_buf();
    }
}

fn parse_paths_map(paths: &serde_json::Map<String, Value>) -> BTreeMap<String, Vec<String>> {
    let mut mapped_paths = BTreeMap::new();
    for (pattern, targets) in paths {
        insert_path_mapping(&mut mapped_paths, pattern, targets);
    }
    mapped_paths
}

fn insert_path_mapping(
    mapped_paths: &mut BTreeMap<String, Vec<String>>,
    pattern: &str,
    targets: &Value,
) {
    let mapped = path_targets(targets);
    if !mapped.is_empty() {
        mapped_paths.insert(pattern.to_string(), mapped);
    }
}

fn path_targets(targets: &Value) -> Vec<String> {
    targets
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(ToOwned::to_owned))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

/// TypeScript adds `.json` when no file has the name as written, so
/// `./tsconfig.base` names `tsconfig.base.json`.
fn resolve_extends_path(config_dir: &Path, extends: &str) -> PathBuf {
    let path = config_dir.join(extends);
    if extends.ends_with(".json") || path.is_file() {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".json");
    PathBuf::from(name)
}

/// The files that the specifier may name through `paths`, or else `baseUrl`.
pub fn map_alias(specifier: &str, options: &CompilerOptions, project_root: &Path) -> Vec<PathBuf> {
    map_paths(specifier, options, project_root)
        .unwrap_or_else(|| base_url_candidate(specifier, options, project_root))
}

/// The targets of the longest `paths` pattern that matches, if one does.
pub fn map_paths(
    specifier: &str,
    options: &CompilerOptions,
    project_root: &Path,
) -> Option<Vec<PathBuf>> {
    let mut matches: Vec<(usize, Vec<PathBuf>)> = Vec::new();
    for (pattern, targets) in &options.paths {
        if let Some(mapped) = map_pattern(pattern, targets, specifier, options, project_root) {
            matches.push(mapped);
        }
    }
    matches.sort_by_key(|a| std::cmp::Reverse(a.0));
    matches.into_iter().next().map(|(_, mapped)| mapped)
}

fn map_pattern(
    pattern: &str,
    targets: &[String],
    specifier: &str,
    options: &CompilerOptions,
    project_root: &Path,
) -> Option<(usize, Vec<PathBuf>)> {
    let star = match_pattern(pattern, specifier)?;
    let mapped = targets
        .iter()
        .map(|target| substitute_star(target, star.as_deref()))
        .filter_map(|target| alias_target_path(&target, options, project_root))
        .collect::<Vec<_>>();
    Some((pattern.len(), mapped))
}

fn base_url_candidate(
    specifier: &str,
    options: &CompilerOptions,
    project_root: &Path,
) -> Vec<PathBuf> {
    let Some(base_url) = &options.base_url else {
        return Vec::new();
    };
    if is_bare_specifier(specifier) && !looks_like_framework_alias(specifier) {
        let candidate = project_relative(project_root, &base_url.join(specifier));
        return candidate.into_iter().collect();
    }
    Vec::new()
}

/// TypeScript starts a target at `baseUrl`, or else at the config that
/// declares `paths`.
fn alias_target_path(
    target: &str,
    options: &CompilerOptions,
    project_root: &Path,
) -> Option<PathBuf> {
    let base = options.base_url.as_ref().unwrap_or(&options.paths_dir);
    project_relative(project_root, &base.join(target))
}

/// The path from the project root, if `path` is inside the project. A config
/// above the root may name files on either side of it.
fn project_relative(project_root: &Path, path: &Path) -> Option<PathBuf> {
    let path = without_dots(path);
    let relative = path.strip_prefix(without_dots(project_root)).ok()?;
    Some(relative.to_path_buf())
}

fn match_pattern(pattern: &str, specifier: &str) -> Option<Option<String>> {
    if let Some((prefix, suffix)) = pattern.split_once('*') {
        return match_star_pattern(prefix, suffix, specifier);
    }
    if pattern == specifier {
        Some(None)
    } else {
        None
    }
}

fn match_star_pattern(prefix: &str, suffix: &str, specifier: &str) -> Option<Option<String>> {
    if specifier.starts_with(prefix) && specifier.ends_with(suffix) {
        let start = prefix.len();
        let end = specifier.len() - suffix.len();
        if start <= end {
            return Some(Some(specifier[start..end].to_string()));
        }
    }
    None
}

fn substitute_star(target: &str, star: Option<&str>) -> String {
    match star {
        Some(value) => target.replace('*', value),
        None => target.to_string(),
    }
}

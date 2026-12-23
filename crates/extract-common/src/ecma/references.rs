//! The configs that a tsconfig names in `references`.

use crate::ecma::paths::without_dots;
use crate::ecma::tsconfig::read_config_value;
use serde_json::Value;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

/// Every config that `config` references, also through a referenced config.
/// Those that it names itself come first, in the order of the file.
pub fn referenced_configs(config: &Path) -> Vec<PathBuf> {
    let mut seen = HashSet::from([identity(config)]);
    let mut found = Vec::new();
    let mut unread = VecDeque::from([config.to_path_buf()]);
    while let Some(current) = unread.pop_front() {
        for path in references_of(&current) {
            // Configs may name each other, so each one is read once.
            if seen.insert(identity(&path)) {
                found.push(path.clone());
                unread.push_back(path);
            }
        }
    }
    found
}

fn references_of(config: &Path) -> Vec<PathBuf> {
    let value = read_config_value(config);
    let references = value.as_ref().and_then(|value| value.get("references"));
    let Some(references) = references.and_then(Value::as_array) else {
        return Vec::new();
    };
    let dir = config.parent().unwrap_or(Path::new("."));
    let paths = references.iter().filter_map(|item| item.get("path"));
    let paths = paths.filter_map(Value::as_str);
    paths.map(|path| referenced_path(dir, path)).collect()
}

/// A reference names a config, or a directory with a `tsconfig.json`.
fn referenced_path(dir: &Path, path: &str) -> PathBuf {
    let path = without_dots(&dir.join(path));
    if path.is_dir() {
        path.join("tsconfig.json")
    } else {
        path
    }
}

fn identity(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

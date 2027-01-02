//! Resolve exports of a checked npm package. JSON objects in the ordered
//! Value keep declaration order, which decides between matching conditions.

use super::{FileIndex, Packages, PendingImport, ResolveResult};
use archmonitor_plugin_api::ImportAccess;
use serde_yaml_ng::Value;
use std::path::{Path, PathBuf};

pub(super) fn resolve(
    index: &FileIndex,
    packages: &Packages,
    import: &PendingImport,
    resolution: ResolveResult,
    access: &mut Vec<ImportAccess>,
) -> ResolveResult {
    let local = packages.local_package(&import.from_file, &import.specifier);
    if let Some(dir) = local.filter(|dir| packages.exports.contains_key(*dir)) {
        return local_export(index, packages, dir, import, resolution, access);
    }
    let ResolveResult::Project(file) = &resolution else {
        return resolution;
    };
    let caller = packages.owner(&import.from_file);
    if let Some(owner) = packages.owner(file).filter(|owner| Some(*owner) != caller) {
        if let Some(exports) = packages.exports.get(owner) {
            access.push(mark(import, exposed(index, owner, exports, import, file)));
        }
    }
    resolution
}

fn local_export(
    index: &FileIndex,
    packages: &Packages,
    dir: &Path,
    import: &PendingImport,
    resolution: ResolveResult,
    access: &mut Vec<ImportAccess>,
) -> ResolveResult {
    let Some(name) = archmonitor_plugin_api::npm_package_name(&import.specifier) else {
        return resolution;
    };
    let key = format!(".{}", &import.specifier[name.len()..]);
    let Some(path) = target(&packages.exports[dir], &key, import) else {
        access.push(mark(import, false));
        return ResolveResult::Unresolved;
    };
    // A package can publish built files and supply only their sources.
    let file = source(index, dir, &path).or(match resolution {
        ResolveResult::Project(file) => Some(file),
        _ => None,
    });
    if let Some(file) = file.filter(|file| packages.owner(file) == Some(dir)) {
        access.push(mark(import, true));
        return ResolveResult::Project(file);
    }
    ResolveResult::Unresolved
}

fn mark(import: &PendingImport, public: bool) -> ImportAccess {
    ImportAccess {
        from_file: import.from_file.clone(),
        line: import.line,
        target: import.specifier.clone(),
        public,
    }
}

fn source(index: &FileIndex, owner: &Path, target: &str) -> Option<PathBuf> {
    let path = owner.join(target.strip_prefix("./")?);
    index
        .variants(&path, "")
        .into_iter()
        .find(|file| index.contains(file))
}

fn exposed(
    index: &FileIndex,
    owner: &Path,
    exports: &Value,
    import: &PendingImport,
    file: &Path,
) -> bool {
    let equals = |key: &str| {
        target(exports, key, import)
            .and_then(|path| source(index, owner, &path))
            .as_deref()
            == Some(file)
    };
    if equals(".") {
        return true;
    }
    let Some(entries) = exports.as_mapping() else {
        return false;
    };
    let Some(path) = file.strip_prefix(owner).ok() else {
        return false;
    };
    let relative = format!("./{}", archmonitor_plugin_api::slash_path(path));
    for (key, value) in entries {
        let Some(key) = key.as_str().filter(|s| s.starts_with("./")) else {
            continue;
        };
        if !key.contains('*') && equals(key) {
            return true;
        }
        let Some(Some(pattern)) = select(value, import) else {
            continue;
        };
        let Some(star) = capture(pattern, &relative) else {
            continue;
        };
        // Check the explicit key again. A more specific null entry may block it.
        if equals(&key.replace('*', star)) {
            return true;
        }
    }
    false
}

fn target(exports: &Value, key: &str, import: &PendingImport) -> Option<String> {
    let table = exports.as_mapping().filter(|map| {
        map.keys()
            .any(|k| k.as_str().is_some_and(|s| s.starts_with('.')))
    });
    let (entry, star) = if let Some(map) = table {
        if let Some(exact) = map.get(key) {
            (exact, "")
        } else {
            let matches = map.iter().filter_map(|(pattern, value)| {
                let pattern = pattern.as_str()?;
                let star = capture(pattern, key)?;
                Some(((pattern.find('*')?, pattern.len()), value, star))
            });
            let (_, value, star) = matches.max_by_key(|(rank, _, _)| *rank)?;
            (value, star)
        }
    } else if key == "." {
        (exports, "")
    } else {
        return None;
    };
    let path = select(entry, import)??;
    if path.matches('*').count().saturating_mul(star.len()) > 65536 {
        return None;
    }
    let path = path.replace('*', star);
    let mut segments = path.strip_prefix("./")?.split('/');
    (!segments.any(|s| matches!(s, ".." | "." | "node_modules"))).then_some(path)
}

fn capture<'a>(pattern: &str, value: &'a str) -> Option<&'a str> {
    let (prefix, suffix) = pattern.split_once('*')?;
    let middle = value.strip_prefix(prefix)?.strip_suffix(suffix)?;
    (!middle.is_empty()).then_some(middle)
}

/// No matching branch continues at the next condition. Null stops the search.
fn select<'a>(value: &'a Value, import: &PendingImport) -> Option<Option<&'a str>> {
    match value {
        Value::String(s) if s.starts_with("./") => Some(Some(s)),
        Value::Null => Some(None),
        Value::Sequence(list) => list.iter().find_map(|item| select(item, import)),
        Value::Mapping(map) => map.iter().find_map(|(key, item)| {
            let active = match key.as_str()? {
                "default" | "node" => true,
                "types" => import.type_only,
                "require" => import.require,
                "import" => !import.require,
                _ => false,
            };
            active.then(|| select(item, import))?
        }),
        _ => None,
    }
}

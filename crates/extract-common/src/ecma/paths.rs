//! Path and module-specifier helpers for TypeScript and JavaScript.

use std::path::{Component, Path, PathBuf};

pub fn normalize_rel(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
            Component::RootDir | Component::Prefix(_) => {}
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// The path without `.` and `..`. Unlike [`normalize_rel`], it keeps a `..`
/// that leaves the start of a relative path. Links are not followed.
pub fn without_dots(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match (component, out.components().next_back()) {
            (Component::CurDir, _) => {}
            (Component::ParentDir, Some(Component::Normal(_))) => {
                out.pop();
            }
            // The parent of the root is the root.
            (Component::ParentDir, Some(Component::RootDir | Component::Prefix(_))) => {}
            (other, _) => out.push(other),
        }
    }
    out
}

pub fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

pub fn is_relative_specifier(specifier: &str) -> bool {
    specifier.starts_with("./")
        || specifier.starts_with("../")
        || specifier == "."
        || specifier == ".."
}

pub fn looks_like_framework_alias(specifier: &str) -> bool {
    specifier.starts_with('$')
}

pub fn is_bare_specifier(specifier: &str) -> bool {
    !is_relative_specifier(specifier) && !specifier.starts_with('/')
}

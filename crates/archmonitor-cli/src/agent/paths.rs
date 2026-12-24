use crate::registry::builtin_frontends;
use archmonitor_core::CheckOptions;
use std::env;
use std::path::{Component, Path, PathBuf};

/// A path below the current directory, as seen from the project root. The file or
/// directory need not exist. A name that is no such path stays as it is.
pub fn from_root(options: &CheckOptions, name: &str) -> String {
    match path_from_root(&options.project_root, name) {
        Some(path) if path.is_empty() => ".".into(),
        Some(path) => path,
        None => name.trim_end_matches('/').to_string(),
    }
}

fn path_from_root(root: &Path, name: &str) -> Option<String> {
    let current = env::current_dir().ok()?;
    if !is_path_in(&current, root, name) {
        return None;
    }
    let path = resolved(&current.join(name));
    let path = path.strip_prefix(root.canonicalize().ok()?).ok()?;
    Some(path.to_string_lossy().replace('\\', "/"))
}

/// Whether `name` is meant as a path below the current directory, and not as a
/// package name or a path below the project root.
fn is_path_in(current: &Path, root: &Path, name: &str) -> bool {
    let path = Path::new(name);
    if current.join(path).exists() {
        return true;
    }
    if root.join(path).exists() {
        return false;
    }
    let mut parts = path.components();
    match (parts.next(), parts.next()) {
        // A new file, such as `orders.py`. Anything else in one part is a name.
        (Some(Component::Normal(_)), None) => is_source_file(path),
        (Some(first @ Component::Normal(_)), Some(_)) => {
            current.join(first).exists() || !root.join(first).exists()
        }
        _ => true,
    }
}

fn is_source_file(path: &Path) -> bool {
    let extension = path.extension().and_then(|extension| extension.to_str());
    let frontends = builtin_frontends();
    let mut known = frontends.iter().flat_map(|it| it.file_extensions());
    extension.is_some_and(|extension| known.any(|it| *it == extension))
}

/// Follow the links in the part of the path that exists, and keep the rest.
fn resolved(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(_) => {
                out.push(part);
                out = out.canonicalize().unwrap_or(out);
            }
            Component::Prefix(_) | Component::RootDir => out.push(part),
        }
    }
    out
}

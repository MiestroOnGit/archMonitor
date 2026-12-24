use archmonitor_core::{CheckOptions, UnitName};
use std::env;
use std::path::{Component, Path, PathBuf};

/// What a person calls a package or a file in the current directory. A path is given as
/// seen from the project root.
pub fn named(options: &CheckOptions, name: &str) -> UnitName {
    let root = &options.project_root;
    let plain = name.trim_end_matches('/').to_string();
    let Ok(current) = env::current_dir() else {
        return UnitName::from(plain);
    };
    let path = path_from_root(&current, root, name);
    match path {
        Some(path) if current.join(name).exists() => UnitName::from(path),
        path if !root.join(name).exists() && can_be_in(&current, root, name) => {
            UnitName { name: plain, path }
        }
        _ => UnitName::from(plain),
    }
}

fn path_from_root(current: &Path, root: &Path, name: &str) -> Option<String> {
    // The check does not follow a link to a source root either.
    let path = without_dots(&current.join(name));
    let path = match path.strip_prefix(root) {
        Ok(path) => path.to_path_buf(),
        Err(_) => {
            let path = behind_links(&path);
            path.strip_prefix(root.canonicalize().ok()?)
                .ok()?
                .to_path_buf()
        }
    };
    let path = path.to_string_lossy().replace('\\', "/");
    Some(if path.is_empty() { ".".into() } else { path })
}

/// Whether `name` can be a new path below the current directory. One that starts like a
/// path below the project root is that.
fn can_be_in(current: &Path, root: &Path, name: &str) -> bool {
    let mut parts = Path::new(name).components();
    match (parts.next(), parts.next()) {
        (Some(first @ Component::Normal(_)), Some(_)) => {
            current.join(first).exists() || !root.join(first).exists()
        }
        _ => true,
    }
}

fn without_dots(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// Follow the links in the part of the path that exists, and keep the rest.
fn behind_links(path: &Path) -> PathBuf {
    let existing = path.ancestors().find_map(|above| {
        let full = above.canonicalize().ok()?;
        Some(full.join(path.strip_prefix(above).ok()?))
    });
    existing.unwrap_or_else(|| path.to_path_buf())
}

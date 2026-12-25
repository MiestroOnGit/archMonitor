use archmonitor_core::{CheckOptions, UnitName};
use std::env;
use std::path::{Component, Path, PathBuf};

/// What a person calls a package or a file in the current directory. A path is given as
/// seen from the project root.
pub fn named(options: &CheckOptions, name: &str) -> UnitName {
    let root = &options.project_root;
    let name = &without_empty_parts(name);
    let plain = name.trim_end_matches('/').to_string();
    let Ok(current) = env::current_dir() else {
        return UnitName::from(plain);
    };
    let path = path_from_root(&current, root, name);
    // Only a path starts like this.
    let is_path = !matches!(
        Path::new(name).components().next(),
        Some(Component::Normal(_)) | None
    );
    match path {
        Some(path) if is_path => UnitName::path(path),
        Some(path) if current.join(name).exists() => UnitName {
            path: Some(path),
            exists: true,
            ..UnitName::from(plain)
        },
        path if !root.join(name).exists() && can_be_in(&current, root, name) => UnitName {
            path,
            ..UnitName::from(plain)
        },
        _ => UnitName::from(plain),
    }
}

/// `src/api` for `src//api`.
fn without_empty_parts(name: &str) -> String {
    let mut name = name.to_string();
    while name.contains("//") {
        name = name.replace("//", "/");
    }
    name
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

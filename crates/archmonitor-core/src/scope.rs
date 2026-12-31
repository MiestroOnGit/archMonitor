//! Paths as a config sees them. A config in `modules/billing` calls the directory
//! `modules/billing/src/api` just `src/api`, and its neighbor `../legacy`.

use crate::graph::GraphPackage;
use archmonitor_plugin_api::slash_path;
use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

/// A setting with paths or globs, which are relative to the config that sets it.
#[derive(Clone, Debug, Default)]
pub struct Scoped<T> {
    /// Directory of the config, relative to the project root. Empty for the config
    /// of the project root itself.
    pub directory: PathBuf,
    pub value: T,
}

impl<T> Scoped<T> {
    pub(crate) fn new(directory: &Path, value: T) -> Self {
        Self {
            directory: directory.to_path_buf(),
            value,
        }
    }
}

/// The part of an absolute path inside `directory`. Keep the spelling of source
/// roots that are links, but allow two names for the project itself.
pub(crate) fn path_inside(path: &Path, directory: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    if let Ok(inside) = path.strip_prefix(directory) {
        return Some(slash_path(inside));
    }
    let (path, directory) = (path.canonicalize().ok()?, directory.canonicalize().ok()?);
    path.strip_prefix(directory).ok().map(slash_path)
}

/// `path` as seen from `directory`. Both are relative to the project root.
pub(crate) fn relative_to<'a>(directory: &Path, path: &'a Path) -> Cow<'a, Path> {
    // A source root outside the project has absolute paths.
    if directory.as_os_str().is_empty() || path.is_absolute() {
        return Cow::Borrowed(path);
    }
    match path.strip_prefix(directory) {
        Ok(inside) if inside.as_os_str().is_empty() => Cow::Borrowed(Path::new(".")),
        Ok(inside) => Cow::Borrowed(inside),
        Err(_) => Cow::Owned(path_through_parents(directory, path)),
    }
}

fn path_through_parents(directory: &Path, path: &Path) -> PathBuf {
    let shared = directory
        .components()
        .zip(path.components())
        .take_while(|(left, right)| left == right)
        .count();
    let up = directory.components().skip(shared);
    let down = path.components().skip(shared);
    up.map(|_| Component::ParentDir)
        .chain(down.filter(|part| *part != Component::CurDir))
        .collect()
}

/// What a config can call a package.
pub(crate) struct PackageNames<'a> {
    pub(crate) id: Cow<'a, str>,
    pub(crate) name: Cow<'a, str>,
    pub(crate) path: String,
}

impl<'a> PackageNames<'a> {
    /// The names that a config in `directory` uses.
    pub(crate) fn new(directory: &Path, package: &'a GraphPackage) -> Self {
        let path = slash_path(&relative_to(directory, &package.path));
        // Many languages name a package after its directory.
        let is_named_by_path =
            !directory.as_os_str().is_empty() && package.name == slash_path(&package.path);
        if is_named_by_path {
            Self {
                id: format!("{}:{path}", package.language).into(),
                name: path.clone().into(),
                path,
            }
        } else {
            Self {
                id: package.id.as_str().into(),
                name: package.name.as_str().into(),
                path,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::relative_to;
    use archmonitor_plugin_api::slash_path;
    use std::path::Path;

    #[test]
    fn paths_are_relative_to_the_directory_of_the_config() {
        for (directory, path, expected) in [
            ("", "src/api", "src/api"),
            ("", ".", "."),
            ("modules/billing", "modules/billing/src/api", "src/api"),
            ("modules/billing", "modules/billing", "."),
            ("modules/billing", "modules/legacy/src", "../legacy/src"),
            ("modules/billing", "modules/billing2", "../billing2"),
            ("modules/billing", "modules", ".."),
            ("modules/billing", "tools", "../../tools"),
            ("modules/billing", ".", "../.."),
        ] {
            let found = relative_to(Path::new(directory), Path::new(path));
            assert_eq!(slash_path(&found), expected, "{path} from {directory:?}");
        }
    }
}

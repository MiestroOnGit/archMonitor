//! The files on `PATH` that are named like a plugin and can run.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const PLUGIN_PREFIX: &str = "archmonitor-plugin-";

/// A plugin to start, with the language that its file name gives.
pub(super) struct Candidate {
    pub language: String,
    pub path: PathBuf,
}

/// The plugins to start, in the order of `PATH` and by name within a directory.
///
/// The first file that can run claims its language. A plugin that is named
/// after a built-in language is left out, so it is never started.
pub(super) fn on_path(builtin_ids: &HashSet<String>) -> Vec<Candidate> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for path in path_dirs().iter().flat_map(|dir| plugin_files(dir)) {
        let Some(language) = plugin_language_id(&path) else {
            continue;
        };
        if builtin_ids.contains(&language) || seen.contains(&language) {
            continue;
        }
        // Like a shell, pass over a file that cannot run and keep looking.
        if !is_executable(&path) {
            continue;
        }
        seen.insert(language.clone());
        found.push(Candidate { language, path });
    }
    found
}

/// The files of a directory with the name of a plugin. A directory lists its
/// files in no fixed order, so sort them.
fn plugin_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| plugin_language_id(path).is_some())
        .collect();
    files.sort();
    files
}

fn plugin_language_id(path: &Path) -> Option<String> {
    let name = plugin_file_name(path)?;
    let language = name.strip_prefix(PLUGIN_PREFIX)?;
    if language.is_empty() || language.contains('.') {
        return None;
    }
    Some(language.to_string())
}

fn plugin_file_name(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    Some(strip_exe_suffix(name))
}

fn strip_exe_suffix(name: &str) -> &str {
    #[cfg(windows)]
    {
        if name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".exe") {
            &name[..name.len() - 4]
        } else {
            name
        }
    }
    #[cfg(not(windows))]
    {
        name
    }
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default()
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    }
}

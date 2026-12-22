//! Path and module-specifier helpers for the TypeScript frontend.

use archmonitor_plugin_api::{LanguageId, SourceFile};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

pub const TS_EXTENSIONS: &[&str] = &["ts", "tsx", "d.ts", "js", "jsx", "mts", "cts", "mjs", "cjs"];
pub const TS_INDEX_FILES: &[&str] = &[
    "index.ts",
    "index.tsx",
    "index.d.ts",
    "index.js",
    "index.jsx",
    "index.mts",
    "index.cts",
];

/// Every discovered file and the language it was assigned to.
#[derive(Clone, Debug)]
pub struct FileIndex {
    files: HashMap<String, LanguageId>,
}

impl FileIndex {
    pub fn new(files: &[SourceFile]) -> Self {
        Self {
            files: files
                .iter()
                .map(|file| (slash_path(&file.relative_path), file.language.clone()))
                .collect(),
        }
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.files.contains_key(&slash_path(path))
    }

    /// TypeScript and JavaScript import each other, and package ids name the
    /// language, so an edge must point at the language of the target file.
    pub fn language_of(&self, path: &Path) -> Option<&LanguageId> {
        self.files.get(&slash_path(path))
    }

    pub fn resolve_module(
        &self,
        candidate: &Path,
        extensions: &[&str],
        index_files: &[&str],
    ) -> Option<PathBuf> {
        let normalized = normalize_rel(candidate);
        if self.contains(&normalized) {
            return Some(normalized);
        }
        let as_str = slash_path(&normalized);
        resolve_existing_module(self, &as_str, extensions, index_files)
    }
}

fn resolve_existing_module(
    index: &FileIndex,
    as_str: &str,
    extensions: &[&str],
    index_files: &[&str],
) -> Option<PathBuf> {
    // `./user.service` names `user.service.ts`, so a dot in the specifier does
    // not mean that the extension is already there.
    if let Some(found) = find_with_extensions(index, as_str, extensions) {
        return Some(found);
    }
    if let Some(found) = rewrite_js_import(index, as_str) {
        return Some(found);
    }
    resolve_index_file(index, as_str, index_files)
}

fn find_with_extensions(index: &FileIndex, as_str: &str, extensions: &[&str]) -> Option<PathBuf> {
    for ext in extensions {
        let with_ext = PathBuf::from(format!("{as_str}.{ext}"));
        if index.contains(&with_ext) {
            return Some(with_ext);
        }
    }
    None
}

/// A specifier may name the compiled file, such as `./foo.js` for `./foo.ts`.
fn rewrite_js_import(index: &FileIndex, as_str: &str) -> Option<PathBuf> {
    let (stem, extension) = as_str.rsplit_once('.')?;
    let sources: &[&str] = match extension {
        "js" => &["ts", "tsx", "d.ts"],
        "jsx" => &["tsx"],
        "mjs" => &["mts", "d.mts"],
        "cjs" => &["cts", "d.cts"],
        _ => return None,
    };
    find_with_extensions(index, stem, sources)
}

fn resolve_index_file(index: &FileIndex, as_str: &str, index_files: &[&str]) -> Option<PathBuf> {
    for name in index_files {
        let index_path = index_file_path(as_str, name);
        if index.contains(&index_path) {
            return Some(index_path);
        }
    }
    None
}

fn index_file_path(as_str: &str, index: &str) -> PathBuf {
    if as_str == "." {
        PathBuf::from(index)
    } else {
        PathBuf::from(format!("{as_str}/{index}"))
    }
}

pub fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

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

pub fn parent_dir(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

pub fn package_name(dir: &Path) -> String {
    let normalized = normalize_rel(dir);
    let name = slash_path(&normalized);
    if name.is_empty() {
        ".".to_string()
    } else {
        name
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

pub fn unquote(text: &str) -> String {
    let trimmed = text.trim();
    let bytes = trimmed.as_bytes();
    if trimmed.len() >= 2 {
        let first = bytes[0];
        let last = bytes[trimmed.len() - 1];
        if (first == b'"' || first == b'\'' || first == b'`') && first == last {
            return trimmed[1..trimmed.len() - 1].to_string();
        }
    }
    trimmed.to_string()
}

/// `env.d.ts`, `env.d.mts`, and `styles.d.css.ts` describe code that is elsewhere.
pub(crate) fn is_declaration_file(path: &Path) -> bool {
    let name = path.file_name().and_then(|name| name.to_str());
    name.is_some_and(|name| name.ends_with("ts") && name.contains(".d."))
}

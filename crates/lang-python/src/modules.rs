//! The project file that an import names.
//!
//! Every table is filled once for an extraction, so an import costs a few
//! lookups however many files the project has.

use crate::pending::PendingImport;
use archmonitor_plugin_api::{slash_path, ExtractContext, SourceFile, SourceLinks};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) struct ModuleIndex {
    by_module: HashMap<String, Vec<PathBuf>>,
    paths: HashSet<PathBuf>,
    /// Files by their path with `/`, for a path that is spelled with `\`.
    by_slash_path: HashMap<String, PathBuf>,
    project_prefixes: HashSet<String>,
    roots: Vec<PathBuf>,
}

impl ModuleIndex {
    pub(crate) fn build(cx: &ExtractContext, files: &[SourceFile]) -> Self {
        let mut index = Self {
            by_module: HashMap::new(),
            paths: HashSet::new(),
            by_slash_path: HashMap::new(),
            project_prefixes: HashSet::new(),
            roots: search_roots(cx),
        };
        for file in files {
            index.register_file(file);
        }
        index
    }

    fn register_file(&mut self, file: &SourceFile) {
        self.paths.insert(file.relative_path.clone());
        self.by_slash_path
            .entry(slash_path(&file.relative_path))
            .or_insert_with(|| file.relative_path.clone());
        self.record_prefixes(&file.relative_path);
        for root in self.roots.clone() {
            self.record_module_name(file, &root);
        }
    }

    fn record_prefixes(&mut self, relative: &Path) {
        if let Some(stem) = relative.file_stem().and_then(|s| s.to_str()) {
            if stem != "__init__" {
                self.project_prefixes.insert(stem.to_string());
            }
        }
        let Some(dir) = relative.parent() else {
            return;
        };
        for part in dir.iter() {
            self.project_prefixes
                .insert(part.to_string_lossy().to_string());
        }
    }

    fn record_module_name(&mut self, file: &SourceFile, root: &Path) {
        let Some(module) = module_name_for_file(&file.relative_path, root) else {
            return;
        };
        if let Some(prefix) = module.split('.').next() {
            self.project_prefixes.insert(prefix.to_string());
        }
        self.by_module
            .entry(module)
            .or_default()
            .push(file.relative_path.clone());
    }

    /// The files that an import names, in the order of the names, each once.
    pub(crate) fn resolve(
        &self,
        import: &PendingImport,
        links: Option<&dyn SourceLinks>,
    ) -> Vec<&Path> {
        let mut found = if import.relative_level > 0 {
            self.resolve_relative(import)
        } else if import.from_import {
            self.resolve_from_import(import)
        } else {
            self.lookup_module(&import.module, &import.from_file)
                .into_iter()
                .collect()
        };
        if found.is_empty() {
            found.extend(self.linked_module(import, links));
        }
        found
    }

    /// Only the module in an import can name the file, never an imported class.
    fn linked_module(
        &self,
        import: &PendingImport,
        links: Option<&dyn SourceLinks>,
    ) -> Option<&Path> {
        let links = links?;
        if import.module.is_empty() || self.is_external(import) {
            return None;
        }
        if import.relative_level > 0 {
            relative_dir(&import.from_file, import.relative_level)?;
        }
        let path = links.module_file(import.site.as_ref()?)?;
        self.paths
            .get(&path)
            .filter(|file| **file != import.from_file)
            .map(PathBuf::as_path)
    }

    fn resolve_relative(&self, import: &PendingImport) -> Vec<&Path> {
        let Some(dir) = relative_dir(&import.from_file, import.relative_level) else {
            return Vec::new();
        };
        let module_dir = module_dir_for(dir, &import.module);
        if !import.from_import {
            return self.lookup_path(&module_dir).into_iter().collect();
        }
        let mut found = self.named_files(import, |name| self.lookup_path(&module_dir.join(name)));
        if found.is_empty() {
            found.extend(self.lookup_path(&module_dir));
        }
        found
    }

    fn resolve_from_import(&self, import: &PendingImport) -> Vec<&Path> {
        let mut found = self.named_files(import, |name| {
            let candidate = qualified_import_name(&import.module, name);
            self.lookup_module(&candidate, &import.from_file)
        });
        if found.is_empty() {
            found.extend(self.lookup_module(&import.module, &import.from_file));
        }
        found
    }

    /// The imported names that are modules of their own.
    fn named_files<'a>(
        &'a self,
        import: &PendingImport,
        lookup: impl Fn(&str) -> Option<&'a Path>,
    ) -> Vec<&'a Path> {
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        let names = import.names.iter().filter(|name| *name != "*");
        for file in names.filter_map(|name| lookup(name)) {
            if seen.insert(file) {
                found.push(file);
            }
        }
        found
    }

    fn lookup_module(&self, module: &str, from_file: &Path) -> Option<&Path> {
        if module.is_empty() {
            return None;
        }
        if let Some(file) = self.lookup_indexed_module(module, from_file) {
            return Some(file);
        }
        self.lookup_module_on_roots(module)
    }

    fn lookup_indexed_module(&self, module: &str, from_file: &Path) -> Option<&Path> {
        let paths = self.by_module.get(module)?;
        let from_dir = from_file.parent().unwrap_or_else(|| Path::new(""));
        let below = paths.iter().find(|path| path.starts_with(from_dir));
        below.or(paths.first()).map(PathBuf::as_path)
    }

    fn lookup_module_on_roots(&self, module: &str) -> Option<&Path> {
        let rel = PathBuf::from(module.replace('.', "/"));
        for root in &self.roots {
            if root.is_absolute() {
                continue;
            }
            let base = rooted_module_path(root, &rel);
            if let Some(file) = self.lookup_path(&base) {
                return Some(file);
            }
        }
        self.lookup_path(&rel)
    }

    /// The module `path.py`, or else the package `path/__init__.py`.
    fn lookup_path(&self, path: &Path) -> Option<&Path> {
        let module_py = module_py_path(path);
        let init_py = path.join("__init__.py");
        let exact = |file: &Path| self.paths.get(file);
        let respelled = |file: &Path| self.by_slash_path.get(&slash_path(file));
        exact(&module_py)
            .or_else(|| exact(&init_py))
            .or_else(|| respelled(&module_py))
            .or_else(|| respelled(&init_py))
            .map(PathBuf::as_path)
    }

    pub(crate) fn is_external(&self, import: &PendingImport) -> bool {
        if import.relative_level > 0 {
            return false;
        }
        let top = import
            .module
            .split('.')
            .next()
            .unwrap_or(import.module.as_str());
        !self.project_prefixes.contains(top)
    }
}

fn qualified_import_name(module: &str, name: &str) -> String {
    if module.is_empty() {
        name.to_string()
    } else {
        format!("{module}.{name}")
    }
}

fn module_dir_for(dir: &Path, module: &str) -> PathBuf {
    if module.is_empty() {
        dir.to_path_buf()
    } else {
        dir.join(module.replace('.', "/"))
    }
}

fn rooted_module_path(root: &Path, rel: &Path) -> PathBuf {
    if root == Path::new(".") || root.as_os_str().is_empty() {
        rel.to_path_buf()
    } else {
        root.join(rel)
    }
}

fn module_py_path(path: &Path) -> PathBuf {
    if path.extension().and_then(|e| e.to_str()) == Some("py") {
        path.to_path_buf()
    } else {
        PathBuf::from(format!("{}.py", slash_path(path)))
    }
}

/// The directory that the dots of a relative import stand for. The project
/// root is the empty path, and no import leads above it.
fn relative_dir(from_file: &Path, level: usize) -> Option<&Path> {
    let mut dir = from_file.parent()?;
    for _ in 1..level {
        dir = dir.parent()?;
    }
    Some(dir)
}

fn search_roots(cx: &ExtractContext) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    roots.push(PathBuf::from("."));
    roots.push(cx.project_root.clone());
    for root in &cx.roots {
        roots.push(root.clone());
        if let Ok(relative) = root.strip_prefix(&cx.project_root) {
            roots.push(relative.to_path_buf());
        }
    }
    roots.push(PathBuf::from("src"));
    roots
}

fn module_name_for_file(relative: &Path, root: &Path) -> Option<String> {
    let stripped = strip_root(relative, root)?;
    let mut parts: Vec<String> = stripped
        .iter()
        .map(|part| part.to_string_lossy().to_string())
        .collect();
    let file = parts.pop()?;
    if !file.ends_with(".py") {
        return None;
    }
    let stem = file.trim_end_matches(".py");
    if stem != "__init__" {
        parts.push(stem.to_string());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("."))
    }
}

fn strip_root(relative: &Path, root: &Path) -> Option<PathBuf> {
    if root == Path::new(".") || root.as_os_str().is_empty() {
        return Some(relative.to_path_buf());
    }
    if relative.starts_with(root) {
        return relative.strip_prefix(root).ok().map(Path::to_path_buf);
    }
    None
}

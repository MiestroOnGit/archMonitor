//! The project file that an import names.
//!
//! Every table is filled once for an extraction, so an import costs a few
//! lookups however many files the project has.

use crate::pending::{Importer, PendingImport};
use archmonitor_plugin_api::{
    slash_path, ExtractContext, LinkQuestion, LinkRequest, LinkUse, Site, SourceFile, SourceLinks,
};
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
        if let Some(importer) = import.runtime {
            return self
                .runtime_module(importer, &import.module)
                .into_iter()
                .collect();
        }
        if import.relative_level > 0
            && relative_dir(&import.from_file, import.relative_level).is_none()
        {
            return Vec::new();
        }
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        for (name, site) in &import.names {
            if name == "*" {
                continue;
            }
            let file = self.destination(import, Some(name), site, links);
            if let Some(file) = file.filter(|file| seen.insert(*file)) {
                found.push(file);
            }
        }
        if found.is_empty() {
            found.extend(self.destination(import, None, &import.sites, links));
        }
        found
    }

    fn destination(
        &self,
        import: &PendingImport,
        child: Option<&str>,
        sites: &[Site],
        links: Option<&dyn SourceLinks>,
    ) -> Option<&Path> {
        let name = child.map_or_else(
            || import.module.clone(),
            |name| qualified_import_name(&import.module, name),
        );
        let paths = self.by_module.get(&name);
        let source = if import.relative_level > 0 {
            let dir = relative_dir(&import.from_file, import.relative_level)?;
            self.lookup_path(&module_dir_for(dir, &name))
        } else {
            self.lookup_module(&name, &import.from_file)
        };
        let ambiguous = import.relative_level == 0
            && paths.is_some_and(|p| p.iter().any(|path| Some(path.as_path()) != source));
        if name.is_empty() || self.is_external(import) || (source.is_some() && !ambiguous) {
            return source;
        }
        let Some((links, origin)) = links.zip(sites.first()) else {
            return source;
        };
        // Try the actual ranges emitted by Python indexers. Only one question
        // is required for an ambiguous import. Disagreement invalidates it.
        if import.type_only {
            links.type_only_import(origin);
        }
        let request = LinkRequest::new(origin, LinkUse::Import, LinkQuestion::Module, false);
        let answers: Vec<_> = sites
            .iter()
            .map(|token| {
                let query = LinkRequest { token, ..request };
                (query, links.probe(query).module)
            })
            .collect();
        let mut targets = answers
            .iter()
            .filter_map(|(query, answer)| Some((*query, answer.as_ref()?)));
        let chosen = targets.next();
        let path = chosen
            .filter(|(_, path)| targets.all(|(_, other)| other == *path))
            .and_then(|(_, path)| self.paths.get(path));
        let allowed = path.filter(|file| {
            **file != import.from_file
                && if ambiguous {
                    paths.is_some_and(|p| p.contains(file))
                } else {
                    module_matches(&name, file)
                }
        });
        let selected = chosen.map_or(origin, |(query, _)| query.token);
        for (mut query, target) in answers {
            query.local = ambiguous && query.token == selected;
            links.finish(query, allowed.is_some() && target.is_some());
        }
        allowed.map(PathBuf::as_path).or(source)
    }

    /// A literal supplied to a runtime importer has no separate module
    /// occurrence in scip-python. Only trust a unique checked destination.
    fn runtime_module(&self, importer: Importer, name: &str) -> Option<&Path> {
        if (matches!(importer, Importer::Importlib) && self.by_module.contains_key("importlib"))
            || matches!(
                name.split('.').next()?,
                "sys"
                    | "builtins"
                    | "importlib"
                    | "os"
                    | "time"
                    | "itertools"
                    | "errno"
                    | "posix"
                    | "nt"
                    | "atexit"
                    | "gc"
                    | "marshal"
                    | "pwd"
            )
        {
            return None;
        }
        let paths = self.by_module.get(name)?;
        let first = paths.first()?;
        paths
            .iter()
            .all(|file| file == first)
            .then_some(first.as_path())
    }

    fn lookup_module(&self, module: &str, from_file: &Path) -> Option<&Path> {
        if module.is_empty() {
            return None;
        }
        if let Some(paths) = self.by_module.get(module) {
            let from_dir = from_file.parent().unwrap_or_else(|| Path::new(""));
            let below = paths.iter().find(|path| path.starts_with(from_dir));
            return below.or(paths.first()).map(PathBuf::as_path);
        }
        self.lookup_module_on_roots(module)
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

pub(crate) fn module_matches(name: &str, path: &Path) -> bool {
    let rel = PathBuf::from(name.replace('.', "/"));
    path.ends_with(module_py_path(&rel)) || path.ends_with(rel.join("__init__.py"))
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

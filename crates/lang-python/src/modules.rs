use crate::pending::PendingImport;
use archmonitor_plugin_api::{slash_path, ExtractContext, SourceFile};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

pub(crate) struct ModuleIndex {
    by_module: HashMap<String, Vec<PathBuf>>,
    by_path: HashMap<PathBuf, SourceFile>,
    project_prefixes: HashSet<String>,
    roots: Vec<PathBuf>,
}

impl ModuleIndex {
    pub(crate) fn build(cx: &ExtractContext, files: &[SourceFile]) -> Self {
        let mut index = Self {
            by_module: HashMap::new(),
            by_path: HashMap::new(),
            project_prefixes: HashSet::new(),
            roots: search_roots(cx),
        };
        for file in files {
            index.register_file(file);
        }
        index
    }

    fn register_file(&mut self, file: &SourceFile) {
        self.by_path
            .insert(file.relative_path.clone(), file.clone());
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

    pub(crate) fn resolve(&self, import: &PendingImport) -> Vec<SourceFile> {
        if import.relative_level > 0 {
            return self.resolve_relative(import);
        }
        if import.from_import {
            return self.resolve_from_import(import);
        }
        self.lookup_module(&import.module, &import.from_file)
            .into_iter()
            .collect()
    }

    fn resolve_relative(&self, import: &PendingImport) -> Vec<SourceFile> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        if let Some(dir) = relative_dir(&import.from_file, import.relative_level) {
            self.collect_from_dir(&dir, import, &mut found, &mut seen);
        }
        found
    }

    fn resolve_from_import(&self, import: &PendingImport) -> Vec<SourceFile> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        let submodule_hit = self.collect_named_submodules(import, &mut found, &mut seen);
        if !submodule_hit {
            self.push_lookup(&import.module, &import.from_file, &mut found, &mut seen);
        }
        found
    }

    fn collect_named_submodules(
        &self,
        import: &PendingImport,
        found: &mut Vec<SourceFile>,
        seen: &mut BTreeSet<PathBuf>,
    ) -> bool {
        let mut submodule_hit = false;
        for name in &import.names {
            if name == "*" {
                continue;
            }
            let candidate = qualified_import_name(&import.module, name);
            let Some(file) = self.lookup_module(&candidate, &import.from_file) else {
                continue;
            };
            submodule_hit = true;
            push_unique(found, seen, file);
        }
        submodule_hit
    }

    fn collect_from_dir(
        &self,
        dir: &Path,
        import: &PendingImport,
        found: &mut Vec<SourceFile>,
        seen: &mut BTreeSet<PathBuf>,
    ) {
        let module_dir = module_dir_for(dir, &import.module);
        if import.from_import {
            self.collect_relative_from(&module_dir, import, found, seen);
            return;
        }
        if let Some(file) = self.lookup_path(&module_dir) {
            push_unique(found, seen, file);
        }
    }

    fn collect_relative_from(
        &self,
        module_dir: &Path,
        import: &PendingImport,
        found: &mut Vec<SourceFile>,
        seen: &mut BTreeSet<PathBuf>,
    ) {
        let mut submodule_hit = false;
        for name in &import.names {
            if name == "*" {
                continue;
            }
            if let Some(file) = self.lookup_path(&module_dir.join(name)) {
                submodule_hit = true;
                push_unique(found, seen, file);
            }
        }
        if !submodule_hit {
            if let Some(file) = self.lookup_path(module_dir) {
                push_unique(found, seen, file);
            }
        }
    }

    fn push_lookup(
        &self,
        module: &str,
        from_file: &Path,
        found: &mut Vec<SourceFile>,
        seen: &mut BTreeSet<PathBuf>,
    ) {
        if let Some(file) = self.lookup_module(module, from_file) {
            push_unique(found, seen, file);
        }
    }

    fn lookup_module(&self, module: &str, from_file: &Path) -> Option<SourceFile> {
        if module.is_empty() {
            return None;
        }
        if let Some(file) = self.lookup_indexed_module(module, from_file) {
            return Some(file);
        }
        self.lookup_module_on_roots(module)
    }

    fn lookup_indexed_module(&self, module: &str, from_file: &Path) -> Option<SourceFile> {
        let paths = self.by_module.get(module)?;
        if paths.len() == 1 {
            return self.by_path.get(&paths[0]).cloned();
        }
        let from_dir = from_file.parent().unwrap_or_else(|| Path::new(""));
        if let Some(path) = paths.iter().find(|path| path.starts_with(from_dir)) {
            return self.by_path.get(path).cloned();
        }
        paths
            .first()
            .and_then(|path| self.by_path.get(path).cloned())
    }

    fn lookup_module_on_roots(&self, module: &str) -> Option<SourceFile> {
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

    fn lookup_path(&self, path: &Path) -> Option<SourceFile> {
        let module_py = module_py_path(path);
        let init_py = path.join("__init__.py");
        self.by_path
            .get(&module_py)
            .or_else(|| self.by_path.get(&init_py))
            .or_else(|| self.lookup_slash_path(&module_py, &init_py))
            .cloned()
    }

    fn lookup_slash_path(&self, module_py: &Path, init_py: &Path) -> Option<&SourceFile> {
        self.by_path.iter().find_map(|(key, file)| {
            if slash_path(key) == slash_path(module_py) || slash_path(key) == slash_path(init_py) {
                Some(file)
            } else {
                None
            }
        })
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

fn push_unique(
    found: &mut Vec<SourceFile>,
    seen: &mut BTreeSet<PathBuf>,
    file: SourceFile,
) -> bool {
    if seen.insert(file.relative_path.clone()) {
        found.push(file);
        true
    } else {
        false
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

fn relative_dir(from_file: &Path, level: usize) -> Option<PathBuf> {
    let mut dir = from_file.parent()?.to_path_buf();
    for _ in 1..level {
        dir = match dir.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        };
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

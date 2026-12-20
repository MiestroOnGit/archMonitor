//! Path, tsconfig, and module-specifier helpers for the TypeScript frontend.

use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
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

#[derive(Clone, Debug, Default)]
pub struct CompilerOptions {
    pub base_url: Option<PathBuf>,
    pub paths: BTreeMap<String, Vec<String>>,
    pub config_dir: PathBuf,
}

#[derive(Clone, Debug)]
pub struct FileIndex {
    files: HashSet<String>,
}

impl FileIndex {
    pub fn new(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            files: paths.into_iter().map(|path| slash_path(&path)).collect(),
        }
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.files.contains(&slash_path(path))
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
        if Path::new(&as_str).extension().is_none() {
            for ext in extensions {
                let with_ext = PathBuf::from(format!("{as_str}.{ext}"));
                if self.contains(&with_ext) {
                    return Some(with_ext);
                }
            }
        } else if as_str.ends_with(".js") {
            // TypeScript often imports `./foo.js` while the source file is `./foo.ts`.
            let stem = as_str.trim_end_matches(".js");
            for ext in ["ts", "tsx", "d.ts"] {
                let rewritten = PathBuf::from(format!("{stem}.{ext}"));
                if self.contains(&rewritten) {
                    return Some(rewritten);
                }
            }
        }
        for index in index_files {
            let index_path = if as_str == "." {
                PathBuf::from(*index)
            } else {
                PathBuf::from(format!("{as_str}/{index}"))
            };
            if self.contains(&index_path) {
                return Some(index_path);
            }
        }
        None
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

pub fn load_compiler_options(
    project_root: &Path,
    from_file: &Path,
    config_names: &[&str],
) -> CompilerOptions {
    let start = project_root.join(parent_dir(from_file));
    let mut dir = start;
    loop {
        for name in config_names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                if let Some(options) = read_compiler_options(&candidate, project_root) {
                    return options;
                }
            }
        }
        if dir == project_root || !dir.starts_with(project_root) {
            break;
        }
        if !dir.pop() {
            break;
        }
    }
    CompilerOptions {
        config_dir: project_root.to_path_buf(),
        ..CompilerOptions::default()
    }
}

fn read_compiler_options(config_path: &Path, project_root: &Path) -> Option<CompilerOptions> {
    let mut visited = HashSet::new();
    read_compiler_options_inner(config_path, project_root, &mut visited)
}

fn read_compiler_options_inner(
    config_path: &Path,
    project_root: &Path,
    visited: &mut HashSet<PathBuf>,
) -> Option<CompilerOptions> {
    let canonical = config_path
        .canonicalize()
        .unwrap_or_else(|_| config_path.to_path_buf());
    if !visited.insert(canonical) {
        return None;
    }
    let raw = fs::read_to_string(config_path).ok()?;
    let value: Value = serde_json::from_str(&strip_jsonc(&raw)).ok()?;
    let config_dir = config_path.parent().unwrap_or(project_root).to_path_buf();

    let mut merged = CompilerOptions {
        config_dir: config_dir.clone(),
        ..CompilerOptions::default()
    };

    if let Some(extends) = value.get("extends") {
        let parents: Vec<String> = match extends {
            Value::String(path) => vec![path.clone()],
            Value::Array(items) => items
                .iter()
                .filter_map(|item| item.as_str().map(ToOwned::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        for parent in parents {
            let parent_path = resolve_extends_path(&config_dir, &parent);
            if let Some(parent_options) =
                read_compiler_options_inner(&parent_path, project_root, visited)
            {
                if parent_options.base_url.is_some() {
                    merged.base_url = parent_options.base_url;
                }
                if !parent_options.paths.is_empty() {
                    merged.paths = parent_options.paths;
                }
            }
        }
    }

    if let Some(options) = value.get("compilerOptions") {
        if let Some(base_url) = options.get("baseUrl").and_then(Value::as_str) {
            merged.base_url = Some(project_relative(project_root, &config_dir.join(base_url)));
        }
        if let Some(paths) = options.get("paths").and_then(Value::as_object) {
            merged.paths.clear();
            for (pattern, targets) in paths {
                let mapped = targets
                    .as_array()
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|item| item.as_str().map(ToOwned::to_owned))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if !mapped.is_empty() {
                    merged.paths.insert(pattern.clone(), mapped);
                }
            }
        }
    }

    merged.config_dir = config_dir;
    Some(merged)
}

fn resolve_extends_path(config_dir: &Path, extends: &str) -> PathBuf {
    let mut path = if Path::new(extends).is_absolute() {
        PathBuf::from(extends)
    } else {
        config_dir.join(extends)
    };
    if path.extension().is_none() {
        path.set_extension("json");
    }
    path
}

pub fn map_alias(specifier: &str, options: &CompilerOptions, project_root: &Path) -> Vec<PathBuf> {
    let mut matches: Vec<(usize, Vec<PathBuf>)> = Vec::new();
    for (pattern, targets) in &options.paths {
        if let Some(star) = match_pattern(pattern, specifier) {
            let mapped = targets
                .iter()
                .map(|target| substitute_star(target, star.as_deref()))
                .map(|target| alias_target_path(&target, options, project_root))
                .collect::<Vec<_>>();
            matches.push((pattern.len(), mapped));
        }
    }
    matches.sort_by_key(|a| std::cmp::Reverse(a.0));
    if let Some((_, mapped)) = matches.into_iter().next() {
        return mapped;
    }
    if let Some(base_url) = &options.base_url {
        if is_bare_specifier(specifier) && !looks_like_framework_alias(specifier) {
            return vec![project_relative(project_root, &base_url.join(specifier))];
        }
    }
    Vec::new()
}

fn alias_target_path(target: &str, options: &CompilerOptions, project_root: &Path) -> PathBuf {
    let base = options
        .base_url
        .clone()
        .unwrap_or_else(|| options.config_dir.clone());
    project_relative(project_root, &base.join(target))
}

fn project_relative(project_root: &Path, path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        project_root.join(path)
    };
    let relative = absolute
        .strip_prefix(project_root)
        .unwrap_or(path)
        .to_path_buf();
    normalize_rel(&relative)
}

fn match_pattern(pattern: &str, specifier: &str) -> Option<Option<String>> {
    if let Some((prefix, suffix)) = pattern.split_once('*') {
        if specifier.starts_with(prefix) && specifier.ends_with(suffix) {
            let start = prefix.len();
            let end = specifier.len() - suffix.len();
            if start <= end {
                return Some(Some(specifier[start..end].to_string()));
            }
        }
        None
    } else if pattern == specifier {
        Some(None)
    } else {
        None
    }
}

fn substitute_star(target: &str, star: Option<&str>) -> String {
    match star {
        Some(value) => target.replace('*', value),
        None => target.to_string(),
    }
}

pub fn strip_jsonc(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    let mut escape = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '/' && i + 1 < chars.len() {
            if chars[i + 1] == '/' {
                i += 2;
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if chars[i + 1] == '*' {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    strip_trailing_commas(&out)
}

fn strip_trailing_commas(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    let mut in_string = false;
    let mut escape = false;
    while i < chars.len() {
        let ch = chars[i];
        if in_string {
            out.push(ch);
            if escape {
                escape = false;
            } else if ch == '\\' {
                escape = true;
            } else if ch == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            in_string = true;
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == ',' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            if j < chars.len() && (chars[j] == '}' || chars[j] == ']') {
                i += 1;
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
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

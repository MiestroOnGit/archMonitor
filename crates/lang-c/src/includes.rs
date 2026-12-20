use archmonitor_plugin_api::{
    slash_path, EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, SourceFile,
    UnresolvedDependency,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug)]
pub struct PendingInclude {
    pub from_file: PathBuf,
    pub from_package: PackageId,
    pub line: u32,
    pub raw: String,
    pub angled: bool,
}

pub fn parse_include_path(text: &str) -> Option<(String, bool)> {
    let trimmed = text.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        return Some((trimmed[1..trimmed.len() - 1].to_string(), false));
    }
    if trimmed.starts_with('<') && trimmed.ends_with('>') && trimmed.len() >= 2 {
        return Some((trimmed[1..trimmed.len() - 1].to_string(), true));
    }
    None
}

pub fn resolve_includes(
    language: &LanguageId,
    cx: &ExtractContext,
    files: &[SourceFile],
    includes: &[PendingInclude],
    facts: &mut LanguageFacts,
) {
    let index = FileIndex::build(cx, files);
    let commands = CompileCommands::load(cx);
    for include in includes {
        match resolve_one(&index, commands.as_ref(), include) {
            Some(target) => {
                if target == include.from_file {
                    continue;
                }
                facts.edges.push(EdgeFact {
                    from_package: include.from_package.clone(),
                    from_file: include.from_file.clone(),
                    to_package: PackageId::new(language, &package_name_for_file(&target)),
                    to_file: Some(target),
                    line: include.line,
                    raw_target: include.raw.clone(),
                });
            }
            None => {
                facts.unresolved.push(UnresolvedDependency {
                    from_package: Some(include.from_package.clone()),
                    from_file: include.from_file.clone(),
                    line: include.line,
                    target: include.raw.clone(),
                    external: include.angled,
                });
            }
        }
    }
}

fn resolve_one(
    index: &FileIndex,
    commands: Option<&CompileCommands>,
    include: &PendingInclude,
) -> Option<PathBuf> {
    if include.raw.is_empty() {
        return None;
    }
    if !include.angled {
        if let Some(found) = index.relative_to_file(&include.from_file, &include.raw) {
            return Some(found);
        }
    }
    if let Some(commands) = commands {
        for dir in commands.include_dirs_for(&include.from_file) {
            if let Some(found) = index.under_dir(&dir, &include.raw) {
                return Some(found);
            }
        }
        return None;
    }
    index.suffix_match(&include.raw)
}

struct FileIndex {
    by_relative: HashMap<String, PathBuf>,
    relatives: Vec<PathBuf>,
    project_root: PathBuf,
}

impl FileIndex {
    fn build(cx: &ExtractContext, files: &[SourceFile]) -> Self {
        let mut by_relative = HashMap::new();
        let mut relatives = Vec::new();
        let mut seen = HashSet::new();
        for file in cx.files.iter().chain(files.iter()) {
            let key = slash_path(&file.relative_path);
            if seen.insert(key.clone()) {
                by_relative.insert(key, file.relative_path.clone());
                relatives.push(file.relative_path.clone());
            }
        }
        Self {
            by_relative,
            relatives,
            project_root: cx.project_root.clone(),
        }
    }

    fn relative_to_file(&self, from_file: &Path, include: &str) -> Option<PathBuf> {
        let dir = from_file.parent().unwrap_or_else(|| Path::new(""));
        let joined = lexical_normalize(&dir.join(include));
        self.lookup_relative(&joined)
    }

    fn under_dir(&self, dir: &Path, include: &str) -> Option<PathBuf> {
        let joined = lexical_normalize(&dir.join(include));
        if let Some(found) = self.lookup_relative(&joined) {
            return Some(found);
        }
        let root = lexical_normalize(&self.project_root);
        if let Ok(relative) = joined.strip_prefix(&root) {
            return self.lookup_relative(relative);
        }
        None
    }

    fn lookup_relative(&self, path: &Path) -> Option<PathBuf> {
        let key = slash_path(path);
        self.by_relative.get(&key).cloned().or_else(|| {
            self.by_relative
                .get(key.trim_start_matches("./"))
                .cloned()
        })
    }

    fn suffix_match(&self, include: &str) -> Option<PathBuf> {
        let needle = include.replace('\\', "/");
        let matches: Vec<PathBuf> = self
            .relatives
            .iter()
            .filter(|path| {
                let hay = slash_path(path);
                hay == needle || hay.ends_with(&format!("/{needle}"))
            })
            .cloned()
            .collect();
        if matches.len() == 1 {
            Some(matches[0].clone())
        } else {
            None
        }
    }
}

struct CompileCommands {
    by_file: HashMap<String, Vec<PathBuf>>,
    all_dirs: Vec<PathBuf>,
}

impl CompileCommands {
    fn load(cx: &ExtractContext) -> Option<Self> {
        let candidates = [
            cx.project_root.join("compile_commands.json"),
            cx.project_root.join("build/compile_commands.json"),
        ];
        let path = candidates.into_iter().find(|path| path.is_file())?;
        let text = std::fs::read_to_string(&path).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        let entries = value.as_array()?;
        let mut by_file: HashMap<String, Vec<PathBuf>> = HashMap::new();
        let mut all_dirs = Vec::new();
        for entry in entries {
            let directory = entry
                .get("directory")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .unwrap_or_else(|| cx.project_root.clone());
            let directory = lexical_normalize(&if directory.is_absolute() {
                directory
            } else {
                cx.project_root.join(directory)
            });
            let file = entry.get("file").and_then(Value::as_str).unwrap_or("");
            let file_path = {
                let raw = PathBuf::from(file);
                if raw.is_absolute() {
                    raw
                } else {
                    directory.join(raw)
                }
            };
            let args = command_args(entry);
            let dirs = include_dirs_from_args(&args, &directory);
            for dir in &dirs {
                if !all_dirs.iter().any(|existing| existing == dir) {
                    all_dirs.push(dir.clone());
                }
            }
            let file_path = lexical_normalize(&file_path);
            let relative = file_path
                .strip_prefix(&cx.project_root)
                .map(Path::to_path_buf)
                .unwrap_or(file_path);
            by_file.insert(slash_path(&relative), dirs);
        }
        Some(Self { by_file, all_dirs })
    }

    fn include_dirs_for(&self, file: &Path) -> Vec<PathBuf> {
        self.by_file
            .get(&slash_path(file))
            .cloned()
            .unwrap_or_else(|| self.all_dirs.clone())
    }
}

fn command_args(entry: &Value) -> Vec<String> {
    if let Some(args) = entry.get("arguments").and_then(Value::as_array) {
        return args
            .iter()
            .filter_map(Value::as_str)
            .map(ToString::to_string)
            .collect();
    }
    entry
        .get("command")
        .and_then(Value::as_str)
        .map(split_command)
        .unwrap_or_default()
}

fn split_command(command: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    for ch in command.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    args.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        args.push(current);
    }
    args
}

fn include_dirs_from_args(args: &[String], directory: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        let raw = if arg == "-I" || arg == "-isystem" || arg == "-iquote" {
            i += 1;
            args.get(i).cloned()
        } else if let Some(rest) = arg.strip_prefix("-I") {
            Some(rest.to_string())
        } else if let Some(rest) = arg.strip_prefix("-isystem") {
            Some(rest.to_string())
        } else if let Some(rest) = arg.strip_prefix("-iquote") {
            Some(rest.to_string())
        } else if let Some(rest) = arg.strip_prefix("--include-directory=") {
            Some(rest.to_string())
        } else {
            None
        };
        if let Some(raw) = raw {
            if !raw.is_empty() {
                let path = PathBuf::from(raw);
                dirs.push(if path.is_absolute() {
                    path
                } else {
                    lexical_normalize(&directory.join(path))
                });
            }
        }
        i += 1;
    }
    dirs
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn package_name_for_file(relative: &Path) -> String {
    let dir = relative.parent().unwrap_or_else(|| Path::new(""));
    if dir.as_os_str().is_empty() {
        ".".to_string()
    } else {
        slash_path(dir)
    }
}

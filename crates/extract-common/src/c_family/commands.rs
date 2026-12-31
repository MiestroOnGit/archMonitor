use archmonitor_plugin_api::{slash_path, ExtractContext};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

pub(crate) struct CompileCommands {
    by_file: HashMap<String, Vec<Vec<PathBuf>>>,
    all_dirs: Vec<PathBuf>,
}

impl CompileCommands {
    pub(crate) fn load(cx: &ExtractContext) -> Option<Self> {
        let path = compile_commands_path(cx)?;
        let text = std::fs::read_to_string(&path).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        Some(Self::from_entries(cx, value.as_array()?))
    }

    pub(super) fn from_entries(cx: &ExtractContext, entries: &[Value]) -> Self {
        let mut by_file: HashMap<String, Vec<Vec<PathBuf>>> = HashMap::new();
        let mut all_dirs = Vec::new();
        for entry in entries {
            record_compile_entry(cx, entry, &mut by_file, &mut all_dirs);
        }
        Self { by_file, all_dirs }
    }

    pub(super) fn commands_for(&self, file: &Path) -> Option<&[Vec<PathBuf>]> {
        self.by_file.get(&slash_path(file)).map(Vec::as_slice)
    }

    pub(super) fn all_dirs(&self) -> &[PathBuf] {
        &self.all_dirs
    }
}

fn compile_commands_path(cx: &ExtractContext) -> Option<PathBuf> {
    let candidates = [
        cx.project_root.join("compile_commands.json"),
        cx.project_root.join("build/compile_commands.json"),
    ];
    candidates.into_iter().find(|path| path.is_file())
}

fn record_compile_entry(
    cx: &ExtractContext,
    entry: &Value,
    by_file: &mut HashMap<String, Vec<Vec<PathBuf>>>,
    all_dirs: &mut Vec<PathBuf>,
) {
    let directory = compile_directory(cx, entry);
    let file_path = compile_file_path(entry, &directory);
    let args = command_args(entry);
    let dirs = include_dirs_from_args(&args, &directory);
    remember_dirs(all_dirs, &dirs);
    let relative = relative_compile_file(cx, &file_path);
    by_file.entry(slash_path(&relative)).or_default().push(dirs);
}

fn compile_directory(cx: &ExtractContext, entry: &Value) -> PathBuf {
    let directory = entry
        .get("directory")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(|| cx.project_root.clone());
    lexical_normalize(&absolute_or_join(&cx.project_root, directory))
}

fn compile_file_path(entry: &Value, directory: &Path) -> PathBuf {
    let file = entry.get("file").and_then(Value::as_str).unwrap_or("");
    let raw = PathBuf::from(file);
    lexical_normalize(&absolute_or_join(directory, raw))
}

fn relative_compile_file(cx: &ExtractContext, file_path: &Path) -> PathBuf {
    file_path
        .strip_prefix(&cx.project_root)
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| file_path.to_path_buf())
}

fn absolute_or_join(base: &Path, path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

fn remember_dirs(all_dirs: &mut Vec<PathBuf>, dirs: &[PathBuf]) {
    for dir in dirs {
        if !all_dirs.iter().any(|existing| existing == dir) {
            all_dirs.push(dir.clone());
        }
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
        quote = consume_command_char(ch, quote, &mut current, &mut args);
    }
    push_current_arg(&mut args, &mut current);
    args
}

fn consume_command_char(
    ch: char,
    quote: Option<char>,
    current: &mut String,
    args: &mut Vec<String>,
) -> Option<char> {
    match quote {
        Some(q) if ch == q => None,
        Some(_) => {
            current.push(ch);
            quote
        }
        None if ch == '"' || ch == '\'' => Some(ch),
        None if ch.is_whitespace() => {
            push_current_arg(args, current);
            None
        }
        None => {
            current.push(ch);
            None
        }
    }
}

fn push_current_arg(args: &mut Vec<String>, current: &mut String) {
    if current.is_empty() {
        return;
    }
    args.push(std::mem::take(current));
}

fn include_dirs_from_args(args: &[String], directory: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if let Some(raw) = include_dir_arg(args, &mut i) {
            push_include_dir(&mut dirs, &raw, directory);
        }
        i += 1;
    }
    dirs
}

fn include_dir_arg(args: &[String], i: &mut usize) -> Option<String> {
    let arg = args.get(*i)?;
    if arg == "-I" || arg == "-isystem" || arg == "-iquote" {
        *i += 1;
        return args.get(*i).cloned();
    }
    if let Some(rest) = arg.strip_prefix("-I") {
        return Some(rest.to_string());
    }
    if let Some(rest) = arg.strip_prefix("-isystem") {
        return Some(rest.to_string());
    }
    if let Some(rest) = arg.strip_prefix("-iquote") {
        return Some(rest.to_string());
    }
    arg.strip_prefix("--include-directory=")
        .map(ToString::to_string)
}

fn push_include_dir(dirs: &mut Vec<PathBuf>, raw: &str, directory: &Path) {
    if raw.is_empty() {
        return;
    }
    dirs.push(resolve_include_dir(raw, directory));
}

fn resolve_include_dir(raw: &str, directory: &Path) -> PathBuf {
    let path = PathBuf::from(raw);
    if path.is_absolute() {
        path
    } else {
        lexical_normalize(&directory.join(path))
    }
}

pub(crate) fn lexical_normalize(path: &Path) -> PathBuf {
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

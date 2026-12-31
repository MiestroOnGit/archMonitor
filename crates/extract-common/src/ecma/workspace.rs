//! A bare import can name the package itself or another package in the same
//! workspace. A matching filename or an exported symbol cannot establish that.

use archmonitor_plugin_api::{read_jsonc, slash_path, ExtractContext};
use globset::{GlobBuilder, GlobMatcher};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Packages {
    roots: HashSet<PathBuf>,
    imports: HashMap<PathBuf, Value>,
    names: HashMap<String, Option<PathBuf>>,
    workspaces: HashMap<PathBuf, Vec<Pattern>>,
}

struct Pattern {
    include: bool,
    matcher: GlobMatcher,
}

impl Packages {
    pub(super) fn load(cx: &ExtractContext) -> Self {
        let dirs: BTreeSet<_> = cx
            .files
            .iter()
            .filter(|f| matches!(f.language.as_str(), "typescript" | "javascript"))
            .flat_map(|f| f.relative_path.ancestors().skip(1))
            .collect();
        let mut packages = Self::default();
        for dir in dirs.into_iter().filter(|dir| !vendor(dir)) {
            packages.read(&cx.project_root, dir);
        }
        packages
    }

    fn read(&mut self, root: &Path, dir: &Path) {
        let path = root.join(dir);
        let manifest = path.join("package.json");
        let package = read_jsonc(&manifest).unwrap_or_default();
        // Even a malformed or unnamed nested package bounds its parent's scope.
        if manifest.is_file() {
            self.roots.insert(dir.to_owned());
        }
        if let Some(name) = package["name"].as_str().filter(|name| !name.is_empty()) {
            self.names
                .entry(name.to_string())
                .and_modify(|owner| *owner = None)
                .or_insert_with(|| Some(dir.to_owned()));
        }
        if package["imports"].is_object() {
            self.imports
                .insert(dir.to_owned(), package["imports"].clone());
        }
        let workspace = path.join("pnpm-workspace.yaml");
        let patterns = if workspace.is_file() {
            let Ok(text) = std::fs::read_to_string(workspace) else {
                return;
            };
            let Ok(yaml) = serde_yaml_ng::from_str::<Value>(&text) else {
                return;
            };
            membership(&yaml["packages"])
        } else {
            let spec = &package["workspaces"];
            membership(if spec.is_object() {
                &spec["packages"]
            } else {
                spec
            })
        };
        if let Some(patterns) = patterns {
            self.workspaces.insert(dir.to_owned(), patterns);
        }
    }

    pub(super) fn owner(&self, file: &Path) -> Option<&Path> {
        if vendor(file) {
            return None;
        }
        file.ancestors()
            .skip(1)
            .find_map(|dir| self.roots.get(dir).map(PathBuf::as_path))
    }

    /// A private imports map belongs only to the nearest package. Prefer exact
    /// keys, then the most specific pattern. Mixed conditions stay advisory.
    pub(super) fn private_import(&self, file: &Path, specifier: &str) -> Option<bool> {
        let imports = self.imports.get(self.owner(file)?)?.as_object()?;
        if let Some(target) = imports.get(specifier) {
            return local_mapping(target);
        }
        let matches = imports.iter().filter_map(|(key, target)| {
            let (prefix, suffix) = key.split_once('*')?;
            let rest = specifier.strip_prefix(prefix)?.strip_suffix(suffix)?;
            (!rest.is_empty()).then_some(((prefix.len(), suffix.len()), target))
        });
        local_mapping(matches.max_by_key(|(priority, _)| *priority)?.1)
    }

    pub(super) fn local_package(&self, file: &Path, specifier: &str) -> Option<&Path> {
        if specifier.contains(':') || BUILTINS.contains(&specifier) {
            return None;
        }
        let count = usize::from(specifier.starts_with('@'));
        let name = specifier
            .match_indices('/')
            .nth(count)
            .map_or(specifier, |(at, _)| &specifier[..at]);
        let target = self.names.get(name)?.as_deref()?;
        let from = self.owner(file)?;
        if from == target || self.in_same_workspace(from, target) {
            return Some(target);
        }
        None
    }

    fn in_same_workspace(&self, from: &Path, target: &Path) -> bool {
        let Some((root, patterns)) = from
            .ancestors()
            .find_map(|dir| self.workspaces.get_key_value(dir))
        else {
            return false;
        };
        let member = |dir: &Path| {
            let Ok(relative) = dir.strip_prefix(root) else {
                return false;
            };
            if relative.as_os_str().is_empty() {
                return true;
            }
            let path = slash_path(relative);
            patterns
                .iter()
                .rev()
                .find(|p| p.matcher.is_match(&path))
                .is_some_and(|p| p.include)
        };
        member(from) && member(target)
    }
}

fn membership(value: &Value) -> Option<Vec<Pattern>> {
    value
        .as_array()?
        .iter()
        .map(|glob| {
            let text = glob.as_str()?;
            let pattern = text.strip_prefix('!').unwrap_or(text);
            let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
            let matcher = GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()
                .ok()?
                .compile_matcher();
            Some(Pattern {
                include: !text.starts_with('!'),
                matcher,
            })
        })
        .collect()
}

pub(super) fn vendor(path: &Path) -> bool {
    path.iter().any(|part| {
        matches!(
            part.to_str(),
            Some("node_modules" | "vendor" | ".yarn" | "bower_components")
        )
    })
}

// Node built-ins that can be imported without the node: prefix.
const BUILTINS: &[&str] = &[
    "_http_agent",
    "_http_client",
    "_http_common",
    "_http_incoming",
    "_http_outgoing",
    "_http_server",
    "_stream_duplex",
    "_stream_passthrough",
    "_stream_readable",
    "_stream_transform",
    "_stream_wrap",
    "_stream_writable",
    "_tls_common",
    "_tls_wrap",
    "assert",
    "assert/strict",
    "async_hooks",
    "buffer",
    "child_process",
    "cluster",
    "console",
    "constants",
    "crypto",
    "dgram",
    "diagnostics_channel",
    "dns",
    "dns/promises",
    "domain",
    "events",
    "fs",
    "fs/promises",
    "http",
    "http2",
    "https",
    "inspector",
    "inspector/promises",
    "module",
    "net",
    "os",
    "path",
    "path/posix",
    "path/win32",
    "perf_hooks",
    "process",
    "punycode",
    "querystring",
    "readline",
    "readline/promises",
    "repl",
    "stream",
    "stream/consumers",
    "stream/promises",
    "stream/web",
    "string_decoder",
    "sys",
    "timers",
    "timers/promises",
    "tls",
    "trace_events",
    "tty",
    "url",
    "util",
    "util/types",
    "v8",
    "vm",
    "wasi",
    "worker_threads",
    "zlib",
];

fn local_mapping(value: &Value) -> Option<bool> {
    let options: Vec<_> = match value {
        Value::String(path) => {
            return Some(path.starts_with("./") && project_path(Path::new(path)))
        }
        Value::Object(conditions) => conditions.values().collect(),
        Value::Array(targets) => targets.iter().collect(),
        _ => return None,
    };
    let mut choices = options
        .into_iter()
        .filter(|v| !v.is_null())
        .map(local_mapping);
    let first = choices.next()?;
    choices
        .all(|option| option == first)
        .then_some(first)
        .flatten()
}

/// Bundler assets and dependencies outside the analyzed tree cannot be required
/// to supply a JS/TS module occurrence.
pub(super) fn project_path(path: &Path) -> bool {
    let asset = matches!(
        path.extension().and_then(|s| s.to_str()),
        Some(
            "json"
                | "jsonc"
                | "css"
                | "scss"
                | "sass"
                | "less"
                | "svg"
                | "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "woff"
                | "woff2"
                | "wasm"
                | "node"
                | "html"
                | "md"
                | "txt"
                | "yaml"
                | "yml"
        )
    );
    !asset && !vendor(path) && !path.starts_with("..")
}

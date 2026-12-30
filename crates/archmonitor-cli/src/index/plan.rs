//! Start at the files of the check. A manifest in an excluded example or in a
//! dependency should never cause us to run its build.

use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Debug)]
pub(super) enum Tool {
    Rust,
    TypeScript,
    Python,
    Go,
    Dotnet,
    Java,
    Clang,
}

#[derive(Eq, PartialEq, Ord, PartialOrd, Debug)]
pub(super) struct Job {
    pub tool: Tool,
    pub directory: PathBuf,
}

#[derive(Default)]
pub(super) struct Plan {
    pub jobs: BTreeMap<Job, Vec<PathBuf>>,
    pub inputs: BTreeSet<PathBuf>,
    pub unsupported: BTreeSet<String>,
}

impl Plan {
    pub fn new(root: &Path, files: &[SourceFile]) -> Self {
        let mut plan = Self::default();
        let dirs: BTreeSet<_> = files.iter().flat_map(|f| parents(root, f)).collect();
        plan.inputs.extend(dirs.into_iter().flat_map(build_files));
        include_configs(root, &mut plan.inputs);
        for file in files {
            if let Some(job) = plan.job(root, file) {
                plan.jobs.entry(job).or_default().push(file.path.clone());
            } else {
                plan.unsupported.insert(file.language.to_string());
            }
        }
        plan
    }

    fn job(&self, root: &Path, file: &SourceFile) -> Option<Job> {
        use Tool::*;
        let tool = match file.language.as_str() {
            "rust" => Rust,
            "typescript" | "javascript" => TypeScript,
            "python" => Python,
            "go" => Go,
            "csharp" => Dotnet,
            "java" | "kotlin" => Java,
            "c" | "cpp" => Clang,
            _ => return None,
        };
        let mut dirs = parents(root, file);
        let has = |dir: &Path, names: &[&str]| {
            names
                .iter()
                .any(|name| self.inputs.contains(&dir.join(name)))
        };
        let matches = |dir: &&Path| match tool {
            Rust => has(dir, &["Cargo.toml"]),
            TypeScript => has(dir, &["tsconfig.json", "jsconfig.json", "package.json"]),
            Python => has(
                dir,
                &[
                    "pyproject.toml",
                    "setup.py",
                    "setup.cfg",
                    "requirements.txt",
                ],
            ),
            Go => has(dir, &["go.mod"]),
            Dotnet => self
                .inputs
                .iter()
                .any(|p| p.parent() == Some(dir) && dotnet(p)),
            Java => has(
                dir,
                &[
                    "pom.xml",
                    "build.gradle",
                    "build.gradle.kts",
                    "scip-java.json",
                ],
            ),
            Clang => has(
                dir,
                &["compile_commands.json", "build/compile_commands.json"],
            ),
        };
        let directory = match tool {
            Rust | Java | Dotnet => dirs.filter(matches).last()?,
            Python | TypeScript => dirs.find(matches).unwrap_or(root),
            _ => dirs.find(matches)?,
        };
        Some(Job {
            tool,
            directory: directory.components().collect(),
        })
    }
}

fn parents<'a>(root: &'a Path, file: &'a SourceFile) -> impl Iterator<Item = &'a Path> {
    file.path
        .ancestors()
        .skip(1)
        .take_while(move |dir| dir.starts_with(root))
}

fn dotnet(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|s| s.to_str()),
        Some("csproj" | "sln" | "slnx")
    )
}

fn build_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let path = entry.path();
        let input = matches!(
            name,
            "Cargo.toml"
                | "Cargo.lock"
                | "rust-toolchain"
                | "rust-toolchain.toml"
                | "package.json"
                | "package-lock.json"
                | "yarn.lock"
                | "pnpm-lock.yaml"
                | "jsconfig.json"
                | "pyproject.toml"
                | "setup.py"
                | "setup.cfg"
                | "requirements.txt"
                | "poetry.lock"
                | "pyrightconfig.json"
                | "uv.lock"
                | "go.mod"
                | "go.sum"
                | "go.work"
                | "go.work.sum"
                | "global.json"
                | "Directory.Build.props"
                | "Directory.Build.targets"
                | "packages.lock.json"
                | "pom.xml"
                | "build.gradle"
                | "build.gradle.kts"
                | "settings.gradle"
                | "settings.gradle.kts"
                | "gradle.properties"
                | "gradle.lockfile"
                | "scip-java.json"
                | "compile_commands.json"
                | "CMakeLists.txt"
        ) || dotnet(&path)
            || (name.starts_with("tsconfig") && name.ends_with(".json"));
        if input && path.is_file() {
            found.push(path);
        }
    }
    for extra in [
        "build/compile_commands.json",
        ".cargo/config.toml",
        ".cargo/config",
    ] {
        let path = dir.join(extra);
        if path.is_file() {
            found.push(path);
        }
    }
    found
}

/// A shared TypeScript config can change which files or imports a build resolves
/// even when it lives in a directory without any source files.
fn include_configs(root: &Path, inputs: &mut BTreeSet<PathBuf>) {
    let mut pending: Vec<_> = inputs
        .iter()
        .filter(|p| {
            p.file_name().is_some_and(|s| {
                s == "jsconfig.json" || s.to_string_lossy().starts_with("tsconfig")
            })
        })
        .cloned()
        .collect();
    let root = root.canonicalize().unwrap_or_else(|_| root.into());
    while let Some(config) = pending.pop() {
        let Some(parent) = config.parent() else {
            continue;
        };
        let Ok(bytes) = fs::read(&config) else {
            continue;
        };
        let Ok(json) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            continue;
        };
        let extends = &json["extends"];
        let bases = extends
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(extends));
        let refs = json["references"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| &r["path"]);
        let paths = bases.iter().chain(refs).filter_map(|p| p.as_str());
        for path in paths.filter_map(|p| local_config(parent, p, &root)) {
            if inputs.insert(path.clone()) {
                pending.push(path);
            }
        }
    }
}

fn local_config(parent: &Path, name: &str, root: &Path) -> Option<PathBuf> {
    let mut path = parent.join(name);
    if path.is_dir() {
        path.push("tsconfig.json");
    } else if !path.is_file() {
        path.as_mut_os_string().push(".json");
    }
    let path = path.canonicalize().ok()?;
    (path.starts_with(root) && path.is_file()).then_some(path)
}

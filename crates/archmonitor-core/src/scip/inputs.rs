//! Build inputs shared by managed indexing and comparisons of two checkouts.
use archmonitor_plugin_api::SourceFile;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// The manifests, lockfiles and shared configurations that can affect resolution.
pub fn scip_build_inputs(root: &Path, files: &[SourceFile]) -> BTreeSet<PathBuf> {
    let dirs = files
        .iter()
        .flat_map(|file| file.relative_path.ancestors().skip(1));
    let dirs: BTreeSet<_> = dirs.map(|dir| root.join(dir)).collect();
    let mut inputs = dirs.into_iter().flat_map(|dir| build_files(&dir)).collect();
    include_configs(root, &mut inputs);
    inputs
}

pub(crate) fn same_build_inputs(root: &Path, other: &Path, files: &[SourceFile]) -> bool {
    let current = scip_build_inputs(root, files);
    let before = scip_build_inputs(other, files);
    current.len() == before.len()
        && current.iter().all(|path| {
            let Ok(relative) = path.strip_prefix(root) else {
                return false;
            };
            let old = other.join(relative);
            before.contains(&old)
                && fs::read(path).is_ok_and(|bytes| fs::read(old).is_ok_and(|b| b == bytes))
        })
}

pub fn is_dotnet_build(path: &Path) -> bool {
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
        ) || is_dotnet_build(&path)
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

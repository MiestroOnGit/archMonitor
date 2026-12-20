use crate::paths::rust_crate_name;
use serde::Deserialize;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct CrateTarget {
    pub crate_name: String,
    pub root_module: String,
    pub manifest_dir: PathBuf,
    pub root_file: PathBuf,
    pub kind: TargetKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Lib,
    Bin,
}

#[derive(Debug, Default, Deserialize)]
struct Manifest {
    package: Option<PackageSection>,
    lib: Option<LibSection>,
    #[serde(default)]
    bin: Vec<BinSection>,
    workspace: Option<WorkspaceSection>,
}

#[derive(Debug, Deserialize)]
struct PackageSection {
    name: String,
}

#[derive(Debug, Default, Deserialize)]
struct LibSection {
    name: Option<String>,
    path: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BinSection {
    name: Option<String>,
    path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct WorkspaceSection {
    #[serde(default)]
    members: Vec<String>,
    #[serde(default)]
    exclude: Vec<String>,
}

pub fn discover_crates(project_root: &Path, rust_files: &[PathBuf]) -> Vec<CrateTarget> {
    let mut manifests = find_manifests(project_root);
    manifests.sort();
    manifests.dedup();

    let mut selected = BTreeSet::new();
    let mut workspace_roots = Vec::new();
    for manifest in &manifests {
        if let Ok(parsed) = read_manifest(manifest) {
            if parsed.workspace.is_some() {
                workspace_roots.push(manifest.clone());
            }
        }
    }

    if workspace_roots.is_empty() {
        selected.extend(manifests.iter().cloned());
    } else {
        for workspace_manifest in &workspace_roots {
            selected.insert(workspace_manifest.clone());
            if let Ok(parsed) = read_manifest(workspace_manifest) {
                if let Some(workspace) = parsed.workspace {
                    let workspace_dir = workspace_manifest.parent().unwrap_or(project_root);
                    for member in expand_members(workspace_dir, &workspace.members) {
                        if workspace
                            .exclude
                            .iter()
                            .any(|exclude| member_matches(workspace_dir, exclude, &member))
                        {
                            continue;
                        }
                        let member_manifest = member.join("Cargo.toml");
                        if member_manifest.is_file() {
                            selected.insert(member_manifest);
                        }
                    }
                }
            }
        }
        for manifest in manifests {
            if selected.iter().any(|kept| kept == &manifest) {
                continue;
            }
            // Keep standalone crates that sit outside discovered workspaces.
            if !workspace_roots.iter().any(|root| {
                manifest.starts_with(root.parent().unwrap_or(project_root)) && manifest != *root
            }) {
                selected.insert(manifest);
            }
        }
    }

    let mut crates = Vec::new();
    let mut seen_roots = BTreeSet::new();
    for manifest in selected {
        match load_crate_targets(project_root, &manifest, rust_files) {
            Ok(targets) => {
                for target in targets {
                    if seen_roots.insert(target.root_file.clone()) {
                        crates.push(target);
                    }
                }
            }
            Err(_) => continue,
        }
    }

    if crates.is_empty() {
        crates.extend(infer_crates(project_root, rust_files));
    }
    crates
}

fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(path).map_err(|err| err.to_string())?;
    toml::from_str(&text).map_err(|err| err.to_string())
}

fn find_manifests(project_root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !project_root.is_dir() {
        return out;
    }
    walk_manifests(project_root, &mut out);
    out
}

fn walk_manifests(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if matches!(
                name.as_ref(),
                "target" | ".git" | "node_modules" | "dist" | "build"
            ) {
                continue;
            }
            walk_manifests(&path, out);
        } else if name == "Cargo.toml" {
            out.push(path);
        }
    }
}

fn expand_members(workspace_dir: &Path, members: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for member in members {
        if member.contains('*') {
            out.extend(expand_glob(workspace_dir, member));
        } else {
            out.push(workspace_dir.join(member));
        }
    }
    out
}

fn expand_glob(workspace_dir: &Path, pattern: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(prefix) = pattern.strip_suffix("/*") {
        let dir = if prefix.is_empty() || prefix == "." {
            workspace_dir.to_path_buf()
        } else {
            workspace_dir.join(prefix)
        };
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() && path.join("Cargo.toml").is_file() {
                    out.push(path);
                }
            }
        }
        return out;
    }
    if let Some(prefix) = pattern.strip_suffix("/**") {
        let dir = workspace_dir.join(prefix);
        collect_crate_dirs(&dir, &mut out);
        return out;
    }
    out.push(workspace_dir.join(pattern.replace('*', "")));
    out
}

fn collect_crate_dirs(dir: &Path, out: &mut Vec<PathBuf>) {
    if dir.join("Cargo.toml").is_file() {
        out.push(dir.to_path_buf());
    }
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_crate_dirs(&path, out);
            }
        }
    }
}

fn member_matches(workspace_dir: &Path, pattern: &str, member: &Path) -> bool {
    let relative = member
        .strip_prefix(workspace_dir)
        .unwrap_or(member)
        .to_string_lossy()
        .replace('\\', "/");
    if pattern.contains('*') {
        expand_glob(workspace_dir, pattern)
            .iter()
            .any(|path| path == member)
    } else {
        relative == pattern
    }
}

fn load_crate_targets(
    project_root: &Path,
    manifest_path: &Path,
    rust_files: &[PathBuf],
) -> Result<Vec<CrateTarget>, String> {
    let parsed = read_manifest(manifest_path)?;
    let Some(package) = parsed.package else {
        return Ok(Vec::new());
    };
    let manifest_dir = manifest_path.parent().unwrap_or(project_root).to_path_buf();
    let manifest_rel = relative_to(project_root, &manifest_dir);
    let package_crate_name = rust_crate_name(&package.name);
    let mut targets = Vec::new();

    let lib_path = parsed
        .lib
        .as_ref()
        .and_then(|lib| lib.path.clone())
        .unwrap_or_else(|| "src/lib.rs".to_string());
    let lib_file = manifest_rel.join(&lib_path);
    let has_lib = file_known(project_root, rust_files, &lib_file) || parsed.lib.is_some();
    if has_lib && file_known(project_root, rust_files, &lib_file) {
        let lib_name = parsed
            .lib
            .as_ref()
            .and_then(|lib| lib.name.clone())
            .map(|name| rust_crate_name(&name))
            .unwrap_or_else(|| package_crate_name.clone());
        targets.push(CrateTarget {
            crate_name: lib_name.clone(),
            root_module: lib_name,
            manifest_dir: manifest_rel.clone(),
            root_file: lib_file,
            kind: TargetKind::Lib,
        });
    }

    let mut bins = parsed.bin;
    if bins.is_empty() {
        let default_main = manifest_rel.join("src/main.rs");
        if file_known(project_root, rust_files, &default_main) {
            bins.push(BinSection {
                name: Some(package.name.clone()),
                path: Some("src/main.rs".to_string()),
            });
        }
        let bin_dir = project_root.join(&manifest_rel).join("src/bin");
        if bin_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(&bin_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                        let stem = path
                            .file_stem()
                            .and_then(|stem| stem.to_str())
                            .unwrap_or("bin")
                            .to_string();
                        bins.push(BinSection {
                            name: Some(stem.clone()),
                            path: Some(format!("src/bin/{stem}.rs")),
                        });
                    }
                }
            }
        }
        for file in rust_files {
            let slash = file.to_string_lossy().replace('\\', "/");
            let prefix = if manifest_rel == Path::new(".") {
                "src/bin/".to_string()
            } else {
                format!(
                    "{}/src/bin/",
                    manifest_rel.to_string_lossy().replace('\\', "/")
                )
            };
            if let Some(rest) = slash.strip_prefix(&prefix) {
                if rest.ends_with(".rs") && !rest.contains('/') {
                    let stem = rest.trim_end_matches(".rs").to_string();
                    if !bins
                        .iter()
                        .any(|bin| bin.name.as_deref() == Some(stem.as_str()))
                    {
                        bins.push(BinSection {
                            name: Some(stem.clone()),
                            path: Some(format!("src/bin/{stem}.rs")),
                        });
                    }
                }
            }
        }
    }

    let lib_root_name = targets
        .iter()
        .find(|target| target.kind == TargetKind::Lib)
        .map(|target| target.root_module.clone());

    for bin in bins {
        let bin_name = bin.name.clone().unwrap_or_else(|| package.name.clone());
        let bin_path = bin.path.unwrap_or_else(|| {
            if bin_name == package.name {
                "src/main.rs".to_string()
            } else {
                format!("src/bin/{bin_name}.rs")
            }
        });
        let root_file = manifest_rel.join(&bin_path);
        if !file_known(project_root, rust_files, &root_file) {
            continue;
        }
        let crate_name = rust_crate_name(&bin_name);
        let root_module = match &lib_root_name {
            Some(lib_name) if lib_name == &crate_name => format!("{crate_name}::bin::{crate_name}"),
            Some(_) => crate_name.clone(),
            None => crate_name.clone(),
        };
        targets.push(CrateTarget {
            crate_name,
            root_module,
            manifest_dir: manifest_rel.clone(),
            root_file,
            kind: TargetKind::Bin,
        });
    }

    Ok(targets)
}

fn infer_crates(project_root: &Path, rust_files: &[PathBuf]) -> Vec<CrateTarget> {
    let mut targets = Vec::new();
    for file in rust_files {
        let slash = file.to_string_lossy().replace('\\', "/");
        if slash.ends_with("src/lib.rs") || slash.ends_with("src/main.rs") {
            let manifest_dir = file
                .parent()
                .and_then(|src| src.parent())
                .unwrap_or(Path::new("."))
                .to_path_buf();
            let crate_name = manifest_dir
                .file_name()
                .and_then(|name| name.to_str())
                .map(rust_crate_name)
                .filter(|name| name != "." && !name.is_empty())
                .unwrap_or_else(|| "crate".to_string());
            let kind = if slash.ends_with("src/lib.rs") {
                TargetKind::Lib
            } else {
                TargetKind::Bin
            };
            targets.push(CrateTarget {
                crate_name: crate_name.clone(),
                root_module: crate_name,
                manifest_dir,
                root_file: file.clone(),
                kind,
            });
        }
    }
    if targets.is_empty() {
        if let Some(file) = rust_files.first() {
            let crate_name = project_root
                .file_name()
                .and_then(|name| name.to_str())
                .map(rust_crate_name)
                .unwrap_or_else(|| "crate".to_string());
            targets.push(CrateTarget {
                crate_name: crate_name.clone(),
                root_module: crate_name,
                manifest_dir: PathBuf::from("."),
                root_file: file.clone(),
                kind: TargetKind::Lib,
            });
        }
    }
    targets
}

fn file_known(project_root: &Path, rust_files: &[PathBuf], relative: &Path) -> bool {
    rust_files.iter().any(|file| file == relative) || project_root.join(relative).is_file()
}

fn relative_to(project_root: &Path, path: &Path) -> PathBuf {
    let relative = path.strip_prefix(project_root).unwrap_or(path);
    if relative.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        relative.to_path_buf()
    }
}

pub fn crate_for_file<'a>(crates: &'a [CrateTarget], file: &Path) -> Option<&'a CrateTarget> {
    crates
        .iter()
        .filter(|target| {
            file.starts_with(&target.manifest_dir) || target.manifest_dir == Path::new(".")
        })
        .max_by_key(|target| target.manifest_dir.as_os_str().len())
}

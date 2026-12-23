use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) package: Option<PackageSection>,
    pub(crate) lib: Option<LibSection>,
    #[serde(default)]
    pub(crate) bin: Vec<BinSection>,
    pub(crate) workspace: Option<WorkspaceSection>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PackageSection {
    pub(crate) name: String,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct LibSection {
    pub(crate) name: Option<String>,
    pub(crate) path: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BinSection {
    pub(crate) name: Option<String>,
    pub(crate) path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct WorkspaceSection {
    #[serde(default)]
    pub(crate) members: Vec<String>,
    #[serde(default)]
    pub(crate) exclude: Vec<String>,
}

pub(crate) fn read_manifest(path: &Path) -> Result<Manifest, String> {
    let text = fs::read_to_string(path).map_err(|err| err.to_string())?;
    toml::from_str(&text).map_err(|err| err.to_string())
}

pub(crate) fn find_manifests(project_root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !project_root.is_dir() {
        return out;
    }
    walk_manifests(project_root, &mut out);
    out
}

fn walk_manifests(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        visit_manifest_entry(entry, out);
    }
}

fn visit_manifest_entry(entry: fs::DirEntry, out: &mut Vec<PathBuf>) {
    let path = entry.path();
    let name = entry.file_name();
    let name = name.to_string_lossy();
    // A link to a directory is not entered. It can lead back up, and with two
    // such links the walk would not end.
    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
        visit_manifest_dir(&path, name.as_ref(), out);
        return;
    }
    if name == "Cargo.toml" {
        out.push(path);
    }
}

fn visit_manifest_dir(path: &Path, name: &str, out: &mut Vec<PathBuf>) {
    if skip_manifest_dir(name) {
        return;
    }
    walk_manifests(path, out);
}

fn skip_manifest_dir(name: &str) -> bool {
    matches!(name, "target" | ".git" | "node_modules" | "dist" | "build")
}

use crate::crate_target::{CrateTarget, TargetKind};
use crate::paths::rust_crate_name;
use std::path::{Path, PathBuf};

pub(crate) fn infer_crates(project_root: &Path, rust_files: &[PathBuf]) -> Vec<CrateTarget> {
    let mut targets = Vec::new();
    for file in rust_files {
        if let Some(target) = infer_crate_root(file) {
            targets.push(target);
        }
    }
    if targets.is_empty() {
        push_fallback_crate(project_root, rust_files, &mut targets);
    }
    targets
}

fn infer_crate_root(file: &Path) -> Option<CrateTarget> {
    let slash = file.to_string_lossy().replace('\\', "/");
    if !is_crate_root_file(&slash) {
        return None;
    }
    let manifest_dir = crate_manifest_dir(file);
    let crate_name = inferred_crate_name(&manifest_dir);
    Some(CrateTarget {
        crate_name: crate_name.clone(),
        root_module: crate_name,
        manifest_dir,
        root_file: file.to_path_buf(),
        kind: crate_root_kind(&slash),
    })
}

fn is_crate_root_file(slash: &str) -> bool {
    slash.ends_with("src/lib.rs") || slash.ends_with("src/main.rs")
}

fn crate_manifest_dir(file: &Path) -> PathBuf {
    file.parent()
        .and_then(|src| src.parent())
        .unwrap_or(Path::new("."))
        .to_path_buf()
}

fn inferred_crate_name(manifest_dir: &Path) -> String {
    manifest_dir
        .file_name()
        .and_then(|name| name.to_str())
        .map(rust_crate_name)
        .filter(|name| name != "." && !name.is_empty())
        .unwrap_or_else(|| "crate".to_string())
}

fn crate_root_kind(slash: &str) -> TargetKind {
    if slash.ends_with("src/lib.rs") {
        TargetKind::Lib
    } else {
        TargetKind::Bin
    }
}

fn push_fallback_crate(
    project_root: &Path,
    rust_files: &[PathBuf],
    targets: &mut Vec<CrateTarget>,
) {
    let Some(file) = rust_files.first() else {
        return;
    };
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

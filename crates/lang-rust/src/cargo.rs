use crate::infer::infer_crates;
use crate::manifest::find_manifests;
use crate::targets::load_crate_targets;
use crate::workspace::select_manifests;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::crate_target::CrateTarget;

pub fn discover_crates(project_root: &Path, rust_files: &[PathBuf]) -> Vec<CrateTarget> {
    let mut manifests = find_manifests(project_root);
    manifests.sort();
    manifests.dedup();
    let selected = select_manifests(project_root, &manifests);
    let mut crates = load_selected_crates(project_root, selected, rust_files);
    // Other checkouts, excluded directories, and files outside the source roots
    // hold crates too, often with the same names.
    crates.retain(|target| rust_files.iter().any(|file| owns_file(target, file)));
    if crates.is_empty() {
        return infer_crates(project_root, rust_files);
    }
    crates
}

fn load_selected_crates(
    project_root: &Path,
    selected: BTreeSet<PathBuf>,
    rust_files: &[PathBuf],
) -> Vec<CrateTarget> {
    let mut crates = Vec::new();
    let mut seen_roots = BTreeSet::new();
    for manifest in selected {
        let Ok(targets) = load_crate_targets(project_root, &manifest, rust_files) else {
            continue;
        };
        push_unique_targets(&mut crates, &mut seen_roots, targets);
    }
    crates
}

fn push_unique_targets(
    crates: &mut Vec<CrateTarget>,
    seen_roots: &mut BTreeSet<PathBuf>,
    targets: Vec<CrateTarget>,
) {
    for target in targets {
        if seen_roots.insert(target.root_file.clone()) {
            crates.push(target);
        }
    }
}

pub fn crate_for_file<'a>(crates: &'a [CrateTarget], file: &Path) -> Option<&'a CrateTarget> {
    crates
        .iter()
        .filter(|target| owns_file(target, file))
        .max_by_key(|target| target.manifest_dir.as_os_str().len())
}

fn owns_file(target: &CrateTarget, file: &Path) -> bool {
    file.starts_with(&target.manifest_dir) || target.manifest_dir == Path::new(".")
}

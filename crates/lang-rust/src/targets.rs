use crate::crate_target::{CrateTarget, TargetKind};
use crate::manifest::{read_manifest, BinSection, LibSection, PackageSection};
use crate::paths::rust_crate_name;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn load_crate_targets(
    project_root: &Path,
    manifest_path: &Path,
    rust_files: &[PathBuf],
) -> Result<Vec<CrateTarget>, String> {
    let parsed = read_manifest(manifest_path)?;
    let Some(package) = parsed.package else {
        return Ok(Vec::new());
    };
    let ctx = TargetCtx::new(project_root, manifest_path, rust_files, package, parsed.lib);
    let mut targets = Vec::new();
    if let Some(lib) = ctx.lib_target() {
        targets.push(lib);
    }
    let lib_root_name = lib_root_name(&targets);
    let bins = ctx.bins(parsed.bin);
    targets.extend(ctx.bin_targets(bins, lib_root_name.as_deref()));
    Ok(targets)
}

struct TargetCtx<'a> {
    project_root: &'a Path,
    rust_files: &'a [PathBuf],
    package: PackageSection,
    lib: Option<LibSection>,
    manifest_rel: PathBuf,
    package_crate_name: String,
}

impl<'a> TargetCtx<'a> {
    fn new(
        project_root: &'a Path,
        manifest_path: &Path,
        rust_files: &'a [PathBuf],
        package: PackageSection,
        lib: Option<LibSection>,
    ) -> Self {
        let manifest_dir = manifest_path.parent().unwrap_or(project_root).to_path_buf();
        let manifest_rel = relative_to(project_root, &manifest_dir);
        let package_crate_name = rust_crate_name(&package.name);
        Self {
            project_root,
            rust_files,
            package,
            lib,
            manifest_rel,
            package_crate_name,
        }
    }

    fn lib_target(&self) -> Option<CrateTarget> {
        let lib_file = crate::paths::normalize_rel(&self.manifest_rel.join(self.lib_path()));
        if !self.has_lib(&lib_file) {
            return None;
        }
        if !file_known(self.project_root, self.rust_files, &lib_file) {
            return None;
        }
        let lib_name = self.lib_name();
        Some(CrateTarget {
            crate_name: lib_name.clone(),
            root_module: lib_name,
            manifest_dir: self.manifest_rel.clone(),
            root_file: lib_file,
            kind: TargetKind::Lib,
        })
    }

    fn lib_path(&self) -> String {
        self.lib
            .as_ref()
            .and_then(|lib| lib.path.clone())
            .unwrap_or_else(|| "src/lib.rs".to_string())
    }

    fn has_lib(&self, lib_file: &Path) -> bool {
        file_known(self.project_root, self.rust_files, lib_file) || self.lib.is_some()
    }

    fn lib_name(&self) -> String {
        self.lib
            .as_ref()
            .and_then(|lib| lib.name.clone())
            .map(|name| rust_crate_name(&name))
            .unwrap_or_else(|| self.package_crate_name.clone())
    }

    fn bins(&self, mut bins: Vec<BinSection>) -> Vec<BinSection> {
        if bins.is_empty() {
            self.discover_default_bins(&mut bins);
        }
        bins
    }

    fn discover_default_bins(&self, bins: &mut Vec<BinSection>) {
        self.push_default_main(bins);
        self.push_src_bin_dir(bins);
        self.push_src_bin_files(bins);
    }

    fn push_default_main(&self, bins: &mut Vec<BinSection>) {
        let default_main = crate::paths::normalize_rel(&self.manifest_rel.join("src/main.rs"));
        if file_known(self.project_root, self.rust_files, &default_main) {
            bins.push(BinSection {
                name: Some(self.package.name.clone()),
                path: Some("src/main.rs".to_string()),
            });
        }
    }

    fn push_src_bin_dir(&self, bins: &mut Vec<BinSection>) {
        let bin_dir = self.project_root.join(&self.manifest_rel).join("src/bin");
        if !bin_dir.is_dir() {
            return;
        }
        let Ok(entries) = fs::read_dir(&bin_dir) else {
            return;
        };
        for entry in entries.flatten() {
            push_bin_from_path(entry.path(), bins);
        }
    }

    fn push_src_bin_files(&self, bins: &mut Vec<BinSection>) {
        let prefix = src_bin_prefix(&self.manifest_rel);
        for file in self.rust_files {
            push_bin_from_rust_file(file, &prefix, bins);
        }
    }

    fn bin_targets(&self, bins: Vec<BinSection>, lib_root_name: Option<&str>) -> Vec<CrateTarget> {
        let mut targets = Vec::new();
        for bin in bins {
            if let Some(target) = self.bin_target(bin, lib_root_name) {
                targets.push(target);
            }
        }
        targets
    }

    fn bin_target(&self, bin: BinSection, lib_root_name: Option<&str>) -> Option<CrateTarget> {
        let bin_name = bin
            .name
            .clone()
            .unwrap_or_else(|| self.package.name.clone());
        let bin_path = bin
            .path
            .unwrap_or_else(|| default_bin_path(&bin_name, &self.package.name));
        let root_file = crate::paths::normalize_rel(&self.manifest_rel.join(&bin_path));
        if !file_known(self.project_root, self.rust_files, &root_file) {
            return None;
        }
        let crate_name = rust_crate_name(&bin_name);
        Some(CrateTarget {
            crate_name: crate_name.clone(),
            root_module: bin_root_module(&crate_name, lib_root_name),
            manifest_dir: self.manifest_rel.clone(),
            root_file,
            kind: TargetKind::Bin,
        })
    }
}

fn lib_root_name(targets: &[CrateTarget]) -> Option<String> {
    targets
        .iter()
        .find(|target| target.kind == TargetKind::Lib)
        .map(|target| target.root_module.clone())
}

fn default_bin_path(bin_name: &str, package_name: &str) -> String {
    if bin_name == package_name {
        "src/main.rs".to_string()
    } else {
        format!("src/bin/{bin_name}.rs")
    }
}

fn bin_root_module(crate_name: &str, lib_root_name: Option<&str>) -> String {
    match lib_root_name {
        Some(lib_name) if lib_name == crate_name => format!("{crate_name}::bin::{crate_name}"),
        Some(_) => crate_name.to_string(),
        None => crate_name.to_string(),
    }
}

fn push_bin_from_path(path: PathBuf, bins: &mut Vec<BinSection>) {
    if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
        return;
    }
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

fn push_bin_from_rust_file(file: &Path, prefix: &str, bins: &mut Vec<BinSection>) {
    let slash = file.to_string_lossy().replace('\\', "/");
    let Some(rest) = slash.strip_prefix(prefix) else {
        return;
    };
    let Some(stem) = bin_stem(rest) else {
        return;
    };
    if bin_name_taken(bins, stem) {
        return;
    }
    bins.push(BinSection {
        name: Some(stem.to_string()),
        path: Some(format!("src/bin/{rest}")),
    });
}

/// The name of the binary with the root `rest` in `src/bin`: `tool` for both
/// `tool.rs` and `tool/main.rs`. Other files below are modules of a binary.
fn bin_stem(rest: &str) -> Option<&str> {
    let stem = rest.strip_suffix("/main.rs");
    let stem = stem.or_else(|| rest.strip_suffix(".rs"))?;
    (!stem.contains('/')).then_some(stem)
}

fn bin_name_taken(bins: &[BinSection], stem: &str) -> bool {
    bins.iter().any(|bin| bin.name.as_deref() == Some(stem))
}

fn src_bin_prefix(manifest_rel: &Path) -> String {
    if manifest_rel == Path::new(".") {
        "src/bin/".to_string()
    } else {
        format!(
            "{}/src/bin/",
            manifest_rel.to_string_lossy().replace('\\', "/")
        )
    }
}

pub(crate) fn file_known(project_root: &Path, rust_files: &[PathBuf], relative: &Path) -> bool {
    let relative = crate::paths::normalize_rel(relative);
    rust_files
        .iter()
        .any(|file| crate::paths::normalize_rel(file) == relative)
        || project_root.join(&relative).is_file()
}

pub(crate) fn relative_to(project_root: &Path, path: &Path) -> PathBuf {
    let relative = path.strip_prefix(project_root).unwrap_or(path);
    if relative.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        relative.to_path_buf()
    }
}

//! Only an explicit index command can start managing a build. The receipt for
//! that build lives outside the checkout, beside the last successful index.

use super::plan::{Job, Plan};
use super::Action;
use crate::temporary::TemporaryDirectory;
use anyhow::{ensure, Context, Result};
use archmonitor_core::ScipCoverage;
use archmonitor_plugin_api::SourceFile;
use sha2::{Digest, Sha256};
use std::env;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

pub(super) struct Cache {
    pub base: PathBuf,
    pub project: PathBuf,
}

impl Cache {
    pub fn for_root(root: &Path) -> Option<Self> {
        let absolute = |name| {
            env::var_os(name)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
        };
        let home = absolute("XDG_CACHE_HOME")
            .or_else(|| absolute("LOCALAPPDATA"))
            .or_else(|| absolute("HOME").map(|path| path.join(".cache")))?;
        let base = home.join("archmonitor/scip");
        let project = base.join("projects").join(key(root));
        Some(Self { base, project })
    }

    pub fn lock(&self, root: &Path, read_only: bool) -> Result<File> {
        ensure!(
            !self.base.starts_with(root),
            "choose an XDG_CACHE_HOME outside the project"
        );
        let path = self.project.join("lock");
        if read_only {
            let lock = File::open(path)?;
            lock.lock_shared()?;
            return Ok(lock);
        }
        fs::create_dir_all(&self.project)?;
        lock_file(&path)
    }

    pub fn directory(&self, job: &Job) -> PathBuf {
        self.project
            .join(format!("{}-{}", job.tool.name(), key(&job.directory)))
    }
}

pub(super) fn lock_file(path: &Path) -> Result<File> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    lock.lock()?;
    Ok(lock)
}

fn key(path: &Path) -> String {
    format!("{:x}", Sha256::digest(path.as_os_str().as_encoded_bytes()))
}

/// Hash names as well as bytes. Moving a file can change the module it belongs to.
pub(super) fn fingerprint(files: &[SourceFile], plan: &Plan) -> Result<String> {
    let mut hash = Sha256::new();
    let mut add = |bytes: &[u8]| {
        hash.update(bytes.len().to_le_bytes());
        hash.update(bytes);
    };
    for file in files {
        add(file.relative_path.as_os_str().as_encoded_bytes());
        add(file.contents.as_bytes());
    }
    for path in &plan.inputs {
        add(path.as_os_str().as_encoded_bytes());
        add(&fs::read(path).with_context(|| format!("reading {}", path.display()))?);
    }
    hash.update(build_profile().as_bytes());
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) fn build_profile() -> String {
    let mut hash = Sha256::new();
    for name in [
        "RUSTFLAGS",
        "RUSTUP_TOOLCHAIN",
        "GOFLAGS",
        "GOOS",
        "GOARCH",
        "VIRTUAL_ENV",
        "JAVA_HOME",
    ] {
        let value = env::var_os(name).unwrap_or_default();
        hash.update((value.len() as u64).to_le_bytes());
        hash.update(value.as_encoded_bytes());
    }
    format!("{:x}", hash.finalize())
}

pub(super) fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) struct Build<'a> {
    pub cache: &'a Cache,
    pub root: &'a Path,
    pub files: &'a [SourceFile],
    pub inputs: &'a str,
    pub action: Action,
}

impl Build<'_> {
    pub fn index(&self, job: &Job, sources: &[PathBuf]) -> Result<Option<Index>> {
        let dir = self.cache.directory(job);
        let receipt = dir.join("receipt");
        let index = dir.join("index.scip");
        let explicit = self.action == Action::Build;
        if !explicit && !receipt.is_file() {
            return Ok(None);
        }
        let key = format!("{} {}", job.tool.version(), self.inputs);
        if !explicit && index.is_file() {
            let expected = format!("{key} {}", digest(&index)?);
            if fs::read_to_string(&receipt).is_ok_and(|s| s == expected) {
                return Ok(Some(Index {
                    path: index,
                    pending: None,
                }));
            }
        }
        ensure!(
            self.action != Action::ReadOnly,
            "managed SCIP index is missing or stale. Run `archmonitor index` to refresh it"
        );

        fs::create_dir_all(&dir)?;
        let temp = TemporaryDirectory::create_in(&dir)?;
        let output = temp.path().join("index.scip");
        job.generate(&self.cache.base, &output, sources)?;
        ensure!(
            output.symlink_metadata().is_ok_and(|m| m.is_file()),
            "no index was written"
        );
        let coverage = ScipCoverage::read(std::slice::from_ref(&output), self.root, self.files)?;
        if let Some(path) = coverage.stale.first() {
            anyhow::bail!("generated a stale index for {}", path.display());
        }
        ensure!(
            coverage
                .covered
                .iter()
                .any(|file| sources.contains(&self.root.join(file))),
            "the index covers no source files of this project"
        );
        let stamp = format!("{key} {}", digest(&output)?);
        fs::write(temp.path().join("receipt"), stamp)?;
        Ok(Some(Index {
            path: output,
            pending: Some((temp, dir)),
        }))
    }
}

/// Keep the previous index and the opt-in intact until the whole build passes.
pub(super) struct Index {
    pub path: PathBuf,
    pub pending: Option<(TemporaryDirectory, PathBuf)>,
}

impl Index {
    pub fn publish(self) -> Result<PathBuf> {
        let Some((temp, dir)) = self.pending else {
            return Ok(self.path);
        };
        let index = dir.join("index.scip");
        fs::rename(self.path, &index)?;
        fs::rename(temp.path().join("receipt"), dir.join("receipt"))?;
        Ok(index)
    }
}

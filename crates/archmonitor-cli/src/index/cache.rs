//! Only an explicit index command can start managing a build. The receipt for
//! that build lives outside the checkout, beside the last successful index.

use super::plan::{Job, Plan};
use anyhow::{ensure, Context, Result};
use archmonitor_core::ScipCoverage;
use archmonitor_plugin_api::SourceFile;
use sha2::{Digest, Sha256};
use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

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

    pub fn lock(&self, root: &Path) -> Result<File> {
        ensure!(
            !self.base.starts_with(root),
            "choose an XDG_CACHE_HOME outside the project"
        );
        fs::create_dir_all(&self.project)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.project.join("lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    pub fn directory(&self, job: &Job) -> PathBuf {
        self.project
            .join(format!("{}-{}", job.tool.name(), key(&job.directory)))
    }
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
    for name in [
        "RUSTFLAGS",
        "RUSTUP_TOOLCHAIN",
        "GOFLAGS",
        "GOOS",
        "GOARCH",
        "VIRTUAL_ENV",
        "JAVA_HOME",
    ] {
        add(env::var_os(name).unwrap_or_default().as_encoded_bytes());
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub(super) struct Build<'a> {
    pub cache: &'a Cache,
    pub root: &'a Path,
    pub files: &'a [SourceFile],
    pub inputs: &'a str,
    pub explicit: bool,
}

impl Build<'_> {
    pub fn index(&self, job: &Job, sources: &[PathBuf]) -> Result<Option<PathBuf>> {
        let dir = self.cache.directory(job);
        let receipt = dir.join("receipt");
        let index = dir.join("index.scip");
        if !self.explicit && !receipt.is_file() {
            return Ok(None);
        }
        let key = format!("{} {}", job.tool.version(), self.inputs);
        if !self.explicit && index.is_file() {
            let expected = format!("{key} {}", digest(&index)?);
            if fs::read_to_string(&receipt).is_ok_and(|s| s == expected) {
                return Ok(Some(index));
            }
        }

        fs::create_dir_all(&dir)?;
        let temp = tempfile::tempdir_in(&dir)?;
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
        let mut stamp = NamedTempFile::new_in(&dir)?;
        write!(stamp, "{key} {}", digest(&output)?)?;
        fs::rename(output, &index)?;
        stamp.persist(receipt)?;
        Ok(Some(index))
    }
}

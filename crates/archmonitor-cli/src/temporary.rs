//! A directory that is removed after use.

use anyhow::{Context, Result};
use std::env;
use std::fs::{self, DirBuilder};
use std::path::{Path, PathBuf};
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    /// Create one in the temporary directory of the system, or in `instead` if that
    /// one lies in `directory`.
    pub fn outside(directory: &Path, instead: &Path) -> Result<Self> {
        let temporary = env::temp_dir();
        let is_inside = fs::canonicalize(&temporary).is_ok_and(|it| it.starts_with(directory));
        Self::create_in(if is_inside { instead } else { &temporary })
    }

    pub(crate) fn create_in(parent: &Path) -> Result<Self> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = now.map_or(0, |now| now.as_nanos());
        let name = format!("archmonitor-{}-{now}", process::id());
        let path = parent.join(name);
        // This fails when the path exists, so nobody can prepare a directory or a
        // link there.
        private_directory()
            .create(&path)
            .with_context(|| format!("failed to create {}", path.display()))?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        // What stays behind does no harm, and the report matters more.
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Other users of the machine cannot read the code in it.
#[cfg(unix)]
fn private_directory() -> DirBuilder {
    use std::os::unix::fs::DirBuilderExt;
    let mut builder = DirBuilder::new();
    builder.mode(0o700);
    builder
}

#[cfg(not(unix))]
fn private_directory() -> DirBuilder {
    DirBuilder::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_directory_is_removed_after_use() {
        let directory = TemporaryDirectory::create_in(&env::temp_dir()).unwrap();
        let path = directory.path().to_path_buf();
        fs::create_dir(path.join("inside")).unwrap();
        fs::write(path.join("inside/file"), "x").unwrap();
        drop(directory);
        assert!(!path.exists());
    }
}

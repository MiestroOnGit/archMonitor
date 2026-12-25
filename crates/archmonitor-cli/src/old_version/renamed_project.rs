//! A project whose directory has another name since the change.

use super::OldVersion;
use anyhow::Result;
use archmonitor_core::{find_project_root, CONFIG_FILES};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

impl OldVersion {
    /// Give the directory of the project its new name in the index, before the files are
    /// unpacked. All paths of the two versions fit together then.
    pub(super) fn follow_renamed_project(&self) -> Result<()> {
        let now = self.project_directory()?;
        let is_top = now.as_os_str().is_empty();
        if is_top || self.config_path.is_some() || !self.files_in_index(now)?.is_empty() {
            return Ok(());
        }
        let old = self.old_project_directory(now)?;
        // The search for renames adds new files to the index.
        self.git(&["read-tree", &self.start])?;
        let Some(old) = old else {
            return Ok(());
        };
        let (old, now) = (git_path(&old), git_path(now));
        let literal = format!(":(literal){old}");
        self.git(&["rm", "-r", "-q", "--cached", "--", &literal])?;
        let files = format!("{}:{old}", self.start);
        self.git(&["read-tree", &format!("--prefix={now}/"), &files])?;
        Ok(())
    }

    /// The directory that most files of the project came from, if it was a project too and
    /// is none any more.
    fn old_project_directory(&self, now: &Path) -> Result<Option<PathBuf>> {
        if !has_config(&self.project_root) {
            return Ok(None);
        }
        let mut places: BTreeMap<PathBuf, usize> = BTreeMap::new();
        for (old, new) in self.renames_in_repository()? {
            let Ok(inside) = new.strip_prefix(now) else {
                continue;
            };
            if old.ends_with(inside) {
                let place = old.ancestors().nth(inside.components().count());
                let place = place.unwrap_or(Path::new(""));
                *places.entry(place.to_path_buf()).or_default() += 1;
            }
        }
        let most = places.into_iter().max_by_key(|(_, files)| *files);
        let Some((old, _)) = most.filter(|(old, _)| !old.as_os_str().is_empty()) else {
            return Ok(None);
        };
        let files = self.files_in_index(&old)?;
        let had_config = files.iter().any(|file| {
            let name = file.file_name().and_then(|name| name.to_str());
            let is_config =
                name.is_some_and(|name| CONFIG_FILES.iter().any(|(config, _)| *config == name));
            is_config && file.parent() == Some(&*old)
        });
        let is_gone = !has_config(&self.repository.join(&old));
        Ok((had_config && is_gone).then_some(old))
    }
}

fn has_config(directory: &Path) -> bool {
    find_project_root(directory).is_ok_and(|(root, _)| root == directory)
}

/// As Git writes a path.
fn git_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

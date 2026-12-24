//! A copy of the project from before a change, taken from Git.

use crate::temporary::TemporaryDirectory;
use anyhow::{bail, Context, Result};
use archmonitor_core::CheckOptions;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The files of a commit in a temporary directory. The working tree and the index
/// of the repository stay as they are.
pub struct OldVersion {
    directory: TemporaryDirectory,
    /// As Git writes it. Windows cannot start a program in a canonical path.
    working_tree: PathBuf,
    repository: PathBuf,
    project_root: PathBuf,
    config_path: Option<PathBuf>,
}

impl OldVersion {
    /// Unpack the commit in which the current branch left `commit`.
    pub fn unpack(options: &CheckOptions, commit: &str) -> Result<Self> {
        let working_tree = git_line(&options.project_root, &["rev-parse", "--show-toplevel"])
            .context("--base needs a Git repository")?;
        let working_tree = PathBuf::from(working_tree);
        let old = Self {
            directory: TemporaryDirectory::new()?,
            repository: canonical(&working_tree)?,
            config_path: options.config_path.as_deref().map(canonical).transpose()?,
            project_root: canonical(&options.project_root)?,
            working_tree,
        };
        // The check looks for this directory to learn where a repository starts,
        // because `.gitignore` files above that do not count.
        fs::create_dir_all(old.tree().join(".git"))
            .context("failed to create a temporary directory")?;
        let start = fork_point(&old.working_tree, commit)?;
        old.git(&["read-tree", &start])?;
        // Forward slashes, because Git takes the prefix as it is.
        let tree = old.tree().to_string_lossy().replace('\\', "/");
        old.git(&["checkout-index", "--all", &format!("--prefix={tree}/")])?;
        Ok(old)
    }

    /// The project root in the copy.
    pub fn project_root(&self) -> Result<PathBuf> {
        let root = self.tree().join(self.project_directory()?);
        // A project that the change adds has no old files.
        fs::create_dir_all(&root).context("failed to create a temporary directory")?;
        Ok(root)
    }

    /// The config that `--config` names, in the copy. One outside the repository
    /// has no old version.
    pub fn config_path(&self) -> Option<PathBuf> {
        let config = self.config_path.as_ref()?;
        match config.strip_prefix(&self.repository) {
            Ok(relative) => Some(self.tree().join(relative)),
            Err(_) => Some(config.clone()),
        }
    }

    /// The files of the project that got another name since, from old to new.
    pub fn renames(&self) -> Result<HashMap<PathBuf, PathBuf>> {
        // Files that Git does not know yet can be the new name of another one. A
        // directory that Git cannot add holds none, so a failure is fine.
        let _ = self.git(&["add", "--intent-to-add", "--ignore-removal", "--", "."]);
        let args = [
            "diff",
            "--find-renames",
            "--diff-filter=R",
            "--name-status",
            "-z",
        ];
        let output = self.git(&args)?;
        let output = String::from_utf8_lossy(&output.stdout);
        let project = self.project_directory()?;
        let below_project = |path: &str| {
            let path = Path::new(path).strip_prefix(project);
            path.ok().map(Path::to_path_buf)
        };
        let fields: Vec<&str> = output.split('\0').collect();
        Ok(fields
            .as_chunks()
            .0
            .iter()
            .filter_map(|[_, old, new]| Some((below_project(old)?, below_project(new)?)))
            .collect())
    }

    fn tree(&self) -> PathBuf {
        self.directory.path().join("tree")
    }

    /// The project root, relative to the repository.
    fn project_directory(&self) -> Result<&Path> {
        self.project_root
            .strip_prefix(&self.repository)
            .context("the project root is not in the Git repository")
    }

    /// Run Git with an index of its own.
    fn git(&self, args: &[&str]) -> Result<Output> {
        let index = self.directory.path().join("index");
        git(&self.working_tree, args, Some(&index))
    }
}

/// The commit that `commit` and the current one have in common.
fn fork_point(repository: &Path, commit: &str) -> Result<String> {
    let wanted = format!("{commit}^{{commit}}");
    if git(
        repository,
        &["rev-parse", "--verify", "--quiet", &wanted],
        None,
    )
    .is_err()
    {
        bail!("Git does not know the base '{commit}'; fetch it first, with its history");
    }
    git_line(repository, &["merge-base", commit, "HEAD"]).with_context(|| {
        format!("found no commit that '{commit}' and HEAD share; fetch the full history first")
    })
}

fn git_line(directory: &Path, args: &[&str]) -> Result<String> {
    let output = git(directory, args, None)?;
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().into())
}

fn git(directory: &Path, args: &[&str], index: Option<&Path>) -> Result<Output> {
    let mut command = Command::new("git");
    command.current_dir(directory).args(args);
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    let output = command.output().context("failed to run git")?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        bail!("git {} failed: {}", args[0], message.trim());
    }
    Ok(output)
}

fn canonical(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).with_context(|| format!("failed to read {}", path.display()))
}

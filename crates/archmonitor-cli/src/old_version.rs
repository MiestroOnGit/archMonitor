//! A copy of the project from before a change, taken from Git.

mod around;
mod copy;
mod history;
mod ignored;
mod places;
mod renamed_project;
mod renames;
mod settings;

use crate::git::{git, git_line, git_without_filters};
use crate::temporary::TemporaryDirectory;
use anyhow::{bail, Context, Result};
use archmonitor_core::CheckOptions;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

/// The files of a commit in a temporary directory. The working tree and the index
/// of the repository stay as they are.
pub struct OldVersion {
    directory: TemporaryDirectory,
    /// As Git writes it. Windows cannot start a program in a canonical path.
    working_tree: PathBuf,
    repository: PathBuf,
    project_root: PathBuf,
    config_path: Option<PathBuf>,
    /// The commit.
    start: String,
    /// The files that Git gives another form in the working tree.
    filtered: Vec<PathBuf>,
    /// The snapshot was built before paths were redirected into the copy.
    original_settings: std::collections::BTreeMap<PathBuf, String>,
}

impl OldVersion {
    /// Unpack the commit in which the current branch left `commit`.
    pub fn unpack(options: &CheckOptions, commit: &str) -> Result<Self> {
        let working_tree = git_line(&options.project_root, &["rev-parse", "--show-toplevel"])
            .context("--base needs a Git repository")?;
        let working_tree = PathBuf::from(working_tree);
        let repository = canonical(&working_tree)?;
        // A check of the project would read a copy that lies in it.
        let git_directory = git_line(&working_tree, &["rev-parse", "--absolute-git-dir"])?;
        let old = Self {
            directory: TemporaryDirectory::outside(&repository, Path::new(&git_directory))?,
            config_path: options.config_path.as_deref().map(canonical).transpose()?,
            project_root: canonical(&options.project_root)?,
            repository,
            start: fork_point(&working_tree, commit)?,
            working_tree,
            filtered: Vec::new(),
            original_settings: Default::default(),
        };
        // The check looks for this directory to learn where a repository starts,
        // because `.gitignore` files above that do not count.
        let marker = if old.working_tree.join(".git").exists() {
            ".git"
        } else {
            ""
        };
        fs::create_dir_all(old.tree().join(marker))
            .context("failed to create a temporary directory")?;
        old.git(&["read-tree", &old.start])?;
        old.follow_renamed_project()?;
        old.git(&["checkout-index", "--all", &old.prefix()])?;
        Ok(old)
    }

    pub(crate) fn original_setting(&self, path: &Path) -> Option<&str> {
        self.original_settings.get(path).map(String::as_str)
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

    /// Where Git unpacks files. Forward slashes, because it takes the prefix as it is.
    fn prefix(&self) -> String {
        let tree = self.tree().to_string_lossy().replace('\\', "/");
        format!("--prefix={tree}/")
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
        git_without_filters(&self.working_tree, args, &self.index())
    }

    fn index(&self) -> PathBuf {
        self.directory.path().join("index")
    }
}

/// The commit that `commit` and the current one have in common.
fn fork_point(repository: &Path, commit: &str) -> Result<String> {
    let wanted = format!("{commit}^{{commit}}");
    if git(repository, &["rev-parse", "--verify", "--quiet", &wanted]).is_err() {
        bail!("Git does not know the base '{commit}'; fetch it first, with its history");
    }
    git_line(repository, &["merge-base", commit, "HEAD"]).with_context(|| {
        format!("found no commit that '{commit}' and HEAD share; fetch the full history first")
    })
}

fn canonical(path: &Path) -> Result<PathBuf> {
    fs::canonicalize(path).with_context(|| format!("failed to read {}", path.display()))
}

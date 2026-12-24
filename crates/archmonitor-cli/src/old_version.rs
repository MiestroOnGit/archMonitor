//! A copy of the project from before a change, taken from Git.

mod copy;
mod ignored;
mod places;
mod settings;

use crate::git::{git, git_line, git_with_index};
use crate::temporary::TemporaryDirectory;
use anyhow::{bail, Context, Result};
use archmonitor_core::{find_project_root, load_config, CheckOptions};
use std::collections::HashMap;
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
            working_tree,
        };
        // The check looks for this directory to learn where a repository starts,
        // because `.gitignore` files above that do not count.
        fs::create_dir_all(old.tree().join(".git"))
            .context("failed to create a temporary directory")?;
        let start = fork_point(&old.working_tree, commit)?;
        old.git(&["read-tree", &start])?;
        old.git(&["checkout-index", "--all", &old.prefix()])?;
        Ok(old)
    }

    /// The project that held this one before the change gave it a config of its own.
    /// The old rules for the code are those of that project, so the check has to
    /// start there.
    pub fn project_around(&self, options: &CheckOptions) -> Result<Option<CheckOptions>> {
        let root = self.project_root()?;
        let above = match find_project_root(&root) {
            Ok((above, _)) if options.config_path.is_none() && above != root => above,
            _ => return Ok(None),
        };
        if !covers(&above, &root)? {
            return Ok(None);
        }
        let levels = root.components().count() - above.components().count();
        let Some(now) = options.project_root.ancestors().nth(levels) else {
            return Ok(None);
        };
        // The change can have moved the config.
        let has_config = find_project_root(now).is_ok_and(|(found, _)| found == now);
        Ok(has_config.then(|| CheckOptions {
            project_root: now.to_path_buf(),
            ..options.clone()
        }))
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
        let _ = self.git(&[
            "add",
            "--intent-to-add",
            "--ignore-removal",
            "--ignore-errors",
            "--",
            ".",
        ]);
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
        git_with_index(&self.working_tree, args, &self.index())
    }

    fn index(&self) -> PathBuf {
        self.directory.path().join("index")
    }
}

/// Whether the check of the project at `above` reads files in `directory`.
fn covers(above: &Path, directory: &Path) -> Result<bool> {
    let config = load_config(above, None)?;
    // An exclude or a root can name a part of the directory only, so ask for a file in it.
    let roots = config.raw.roots.iter().map(|root| above.join(root));
    let roots: Vec<PathBuf> = roots.map(|root| root.components().collect()).collect();
    let is_in_root = |root: &PathBuf| directory.starts_with(root) || root.starts_with(directory);
    let is_in_roots = roots.is_empty() || roots.iter().any(is_in_root);
    let inside = directory.strip_prefix(above).unwrap_or(directory);
    Ok(is_in_roots && !config.excludes(inside)?)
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

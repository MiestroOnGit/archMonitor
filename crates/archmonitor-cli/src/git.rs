//! Run Git.

use anyhow::{bail, Context, Result};
use std::env;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// Git sets these for a hook. They name its repository and win over the directory
/// that a command runs in.
const OF_A_HOOK: &[&str] = &[
    "GIT_COMMON_DIR",
    "GIT_DIR",
    "GIT_INDEX_FILE",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_WORK_TREE",
];

/// Run Git in `directory`. An error has the message of Git.
pub fn git(directory: &Path, args: &[&str]) -> Result<Output> {
    checked(command(directory, args), args[0])
}

/// The first line that Git prints.
pub fn git_line(directory: &Path, args: &[&str]) -> Result<String> {
    let output = git(directory, args)?;
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().into())
}

/// Run Git with an index of its own, and without the attributes of the repository.
/// They can start a filter for each file, such as one that downloads large files.
pub fn git_with_index(directory: &Path, args: &[&str], index: &Path) -> Result<Output> {
    let mut empty_tree = command(directory, &["hash-object", "-t", "tree", "--stdin"]);
    empty_tree.stdin(Stdio::null());
    let empty_tree = checked(empty_tree, "hash-object")?.stdout;
    let mut command = command(directory, args);
    command
        .env("GIT_INDEX_FILE", index)
        .env(
            "GIT_ATTR_SOURCE",
            String::from_utf8_lossy(&empty_tree).trim(),
        )
        // Before 2.41, Git does not know the variable above.
        .env("GIT_LFS_SKIP_SMUDGE", "1");
    checked(command, args[0])
}

/// Run Git with an index of its own, on the files that `list` names.
pub fn git_with_attributes(
    directory: &Path,
    args: &[&str],
    index: &Path,
    list: &Path,
) -> Result<Output> {
    let mut command = command(directory, args);
    command
        .env("GIT_INDEX_FILE", index)
        .stdin(File::open(list)?);
    checked(command, args[0])
}

fn command(directory: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command.current_dir(directory).args(args);
    for name in OF_A_HOOK {
        command.env_remove(name);
    }
    if let Some((git_directory, work_tree)) = named_work_tree(directory) {
        command
            .env("GIT_DIR", git_directory)
            .env("GIT_WORK_TREE", work_tree);
    }
    command
}

/// A repository that a person names by both variables, because its files lie elsewhere.
/// A hook gets the first one only.
fn named_work_tree(directory: &Path) -> Option<(PathBuf, PathBuf)> {
    let named = |name| std::path::absolute(env::var_os(name)?).ok();
    let work_tree = named("GIT_WORK_TREE")?;
    let is_inside = fs::canonicalize(directory)
        .ok()?
        .starts_with(fs::canonicalize(&work_tree).ok()?);
    is_inside.then_some((named("GIT_DIR")?, work_tree))
}

fn checked(mut command: Command, name: &str) -> Result<Output> {
    let output = command.output().context("failed to run git")?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        bail!("git {name} failed: {}", message.trim());
    }
    Ok(output)
}

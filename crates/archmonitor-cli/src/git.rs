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
pub fn git_without_filters(directory: &Path, args: &[&str], index: &Path) -> Result<Output> {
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

/// Run Git with an index of its own, on the files that `list` names. They have the
/// attributes of the commit `attributes`.
pub fn git_with_filters(
    directory: &Path,
    args: &[&str],
    index: &Path,
    list: &Path,
    attributes: &str,
) -> Result<Output> {
    let mut command = command(directory, args);
    command
        .env("GIT_INDEX_FILE", index)
        .env("GIT_ATTR_SOURCE", attributes)
        .stdin(File::open(list)?);
    checked(command, args[0])
}

fn command(directory: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    command.current_dir(directory).args(args);
    // Git would write to the index of the person when it compares files.
    command.env("GIT_OPTIONAL_LOCKS", "0");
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
    let git_directory = named("GIT_DIR")?;
    let mut work_tree = named("GIT_WORK_TREE")?;
    if Path::new(&env::var_os("GIT_WORK_TREE")?).is_relative() {
        // A hook starts at the top of the files, and can have gone elsewhere since.
        work_tree = with_its_files(&git_directory, &work_tree)?;
    }
    let is_inside = fs::canonicalize(directory)
        .ok()?
        .starts_with(fs::canonicalize(&work_tree).ok()?);
    is_inside.then_some((git_directory, work_tree))
}

/// The directory at or above `start` that has the most files of the repository.
fn with_its_files(git_directory: &Path, start: &Path) -> Option<PathBuf> {
    let mut command = Command::new("git");
    command.arg("--git-dir").arg(git_directory);
    command.args(["ls-tree", "-z", "--full-tree", "--name-only", "HEAD"]);
    let names = checked(command, "ls-tree").ok()?.stdout;
    let names = String::from_utf8_lossy(&names);
    let names: Vec<&str> = names.split('\0').filter(|name| !name.is_empty()).collect();
    let files = |directory: &&Path| {
        let there = names.iter().filter(|name| directory.join(name).exists());
        there.count()
    };
    let above = start.ancestors().filter(|directory| files(directory) > 0);
    // Of several, the last one is the highest.
    let best = above.max_by_key(files).unwrap_or(start);
    Some(best.to_path_buf())
}

fn checked(mut command: Command, name: &str) -> Result<Output> {
    let output = command.output().context("failed to run git")?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        bail!("git {name} failed: {}", message.trim());
    }
    Ok(output)
}

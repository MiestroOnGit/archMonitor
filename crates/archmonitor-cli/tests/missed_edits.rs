//! `missed_edits` names files that nearly always change with a file of the change. It only
//! warns, so no check here may fail because of it.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;

const CONFIG: &str = "severity: error\nroots: [.]\nrules:\n  missed_edits: true\n";
const PASSED: &str = "0 error(s), 0 warning(s)";
const PAIR: &[&str] = &["api.py", "docs/api.md"];

struct Repository(TempDir);

impl Repository {
    fn new() -> Self {
        let repository = Self(TempDir::new().unwrap());
        repository.git(&["init", "-q", "-b", "main"]);
        repository.write("archmonitor.yaml", CONFIG);
        repository.commit(&[]);
        repository
    }

    /// One in which so many commits edited these files together.
    fn with_commits(times: usize, files: &[&str]) -> Self {
        let repository = Self::new();
        repository.commits(times, files);
        repository
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.path().join(file)
    }

    fn write(&self, file: &str, text: &str) {
        fs::create_dir_all(self.path(file).parent().unwrap()).unwrap();
        fs::write(self.path(file), text).unwrap();
    }

    /// Add a line to each file.
    fn edit(&self, files: &[&str]) {
        for file in files {
            let text = fs::read_to_string(self.path(file)).unwrap_or_default();
            self.write(file, &format!("{text}x = 1\n"));
        }
    }

    fn commit(&self, files: &[&str]) {
        self.edit(files);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "state"]);
    }

    fn commits(&self, times: usize, files: &[&str]) {
        for _ in 0..times {
            self.commit(files);
        }
    }

    fn git(&self, args: &[&str]) -> String {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        let command = command.current_dir(self.0.path()).args(identity).args(args);
        let command = command.env_remove("GIT_DIR").env_remove("GIT_INDEX_FILE");
        let output = command.output().unwrap();
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "git {args:?}: {message}");
        String::from_utf8(output.stdout).unwrap().trim().into()
    }

    /// The strictest check there is, of what is not committed yet.
    fn check(&self) -> Assert {
        self.check_in(".")
    }

    fn check_in(&self, directory: &str) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        let command = command.current_dir(self.path(directory));
        let strict = ["check", "--base", "main", "--fail-on", "warn"];
        command.args(strict).assert()
    }

    fn assert_passes(&self) {
        self.check().success().stdout(contains(PASSED));
    }
}

fn missed(file: &str, both: usize, all: usize, edited: &str) -> String {
    format!("warn missed_edits {file} file is not part of the change, but {both} of the {all} recent commits that edited {edited} also edited it\n")
}

#[test]
fn a_file_that_always_changes_with_another_is_missed() {
    let repository = Repository::with_commits(7, PAIR);
    repository.assert_passes();
    repository.edit(&["api.py"]);
    repository
        .check()
        .success()
        .stdout(contains(missed("docs/api.md", 7, 7, "api.py")))
        .stdout(contains(
            "  fix: Read this file and decide whether this change needs an edit there. If it does not, leave the file as it is.\n",
        ))
        .stdout(contains("0 error(s), 1 warning(s)"));
}

/// Commits, the index, and the working tree make up the change together.
#[test]
fn the_other_file_can_be_anywhere_in_the_change() {
    let repository = Repository::with_commits(7, PAIR);
    repository.edit(PAIR);
    repository.assert_passes();
    repository.git(&["checkout", "-q", "-b", "change"]);
    repository.commit(&["api.py"]);
    let warning = missed("docs/api.md", 7, 7, "api.py");
    repository.git(&["reset", "-q", "--hard"]);
    repository.assert_passes();

    let repository = Repository::with_commits(7, PAIR);
    repository.git(&["checkout", "-q", "-b", "change"]);
    repository.commit(&["api.py"]);
    repository.check().success().stdout(contains(warning));
    repository.edit(&["docs/api.md"]);
    repository.assert_passes();
    repository.git(&["add", "-A"]);
    repository.assert_passes();
    repository.git(&["mv", "docs/api.md", "docs/guide.md"]);
    repository.assert_passes();
    repository.git(&["rm", "-q", "-f", "docs/guide.md"]);
    repository.assert_passes();
}

#[test]
fn a_few_commits_or_too_many_exceptions_say_nothing() {
    let repository = Repository::with_commits(6, PAIR);
    repository.edit(&["api.py"]);
    repository.assert_passes();

    let repository = Repository::with_commits(9, PAIR);
    repository.commit(&["api.py"]);
    repository.edit(&["api.py"]);
    let warning = missed("docs/api.md", 9, 10, "api.py");
    repository.check().success().stdout(contains(warning));
    repository.git(&["checkout", "-q", "."]);
    repository.commit(&["api.py"]);
    repository.edit(&["api.py"]);
    repository.assert_passes();
}

#[test]
fn a_change_of_many_files_says_nothing() {
    let many: Vec<String> = (0..19).map(|number| format!("part{number}.py")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let all = [PAIR, &many].concat();
    let repository = Repository::with_commits(8, &all);
    repository.edit(&["api.py"]);
    repository.assert_passes();

    let repository = Repository::with_commits(7, PAIR);
    repository.edit(&["api.py"]);
    repository.edit(&many);
    let warning = missed("docs/api.md", 7, 7, "api.py");
    repository.check().success().stdout(contains(warning));
    repository.edit(&["one-more.py"]);
    repository.assert_passes();
}

#[test]
fn a_test_may_change_alone_but_can_be_missed() {
    let repository = Repository::with_commits(7, &["api.py", "test_api.py"]);
    repository.edit(&["test_api.py"]);
    repository.assert_passes();
    repository.git(&["checkout", "-q", "."]);
    repository.edit(&["api.py"]);
    let warning = missed("test_api.py", 7, 7, "api.py");
    repository.check().success().stdout(contains(warning));
}

#[test]
fn files_keep_their_history_when_they_move() {
    let repository = Repository::with_commits(4, PAIR);
    repository.git(&["mv", "api.py", "service.py"]);
    repository.commit(&[]);
    repository.git(&["mv", "docs/api.md", "docs/service.md"]);
    repository.commit(&[]);
    // Another file with the old name is not the one that moved.
    repository.commit(&["docs/api.md"]);
    repository.commits(4, &["service.py", "docs/service.md"]);
    repository.edit(&["service.py"]);
    let warning = missed("docs/service.md", 8, 8, "service.py");
    repository.check().success().stdout(contains(warning));

    repository.git(&["mv", "service.py", "server.py"]);
    let warning = missed("docs/service.md", 8, 8, "server.py");
    repository.check().success().stdout(contains(warning));
}

#[test]
fn a_file_that_is_gone_is_not_missed() {
    let repository = Repository::with_commits(8, PAIR);
    repository.git(&["rm", "-q", "docs/api.md"]);
    repository.commit(&[]);
    repository.edit(&["api.py"]);
    repository.assert_passes();
}

#[test]
fn a_merge_counts_as_one_commit() {
    let repository = Repository::new();
    for _ in 0..7 {
        repository.git(&["checkout", "-q", "-b", "topic"]);
        repository.commit(&["api.py"]);
        repository.commit(&["docs/api.md"]);
        repository.git(&["checkout", "-q", "main"]);
        repository.git(&["merge", "-q", "--no-ff", "-m", "merge", "topic"]);
        repository.git(&["branch", "-q", "-d", "topic"]);
    }
    repository.edit(&["api.py"]);
    let warning = missed("docs/api.md", 7, 7, "api.py");
    repository.check().success().stdout(contains(warning));
}

#[test]
fn lock_files_and_changelogs_are_not_missed() {
    let files = ["api.py", "poetry.lock", "CHANGELOG.md", "dist/api.js"];
    let repository = Repository::with_commits(7, &files);
    repository.edit(&["api.py"]);
    repository.assert_passes();
}

/// Each missing file gets one finding, about the file that it goes with most.
#[test]
fn the_strongest_partner_is_named() {
    let repository = Repository::with_commits(9, &["api.py", "client.py", "docs/api.md"]);
    repository.commit(&["client.py"]);
    repository.edit(&["api.py", "client.py"]);
    let warning = missed("docs/api.md", 9, 9, "api.py");
    let one = contains(warning).and(contains("1 warning(s)"));
    repository.check().success().stdout(one);
}

#[test]
fn the_config_and_a_comment_can_leave_files_out() {
    for config in [
        format!("{CONFIG}exclude: ['docs/**']\n"),
        CONFIG.replace("true", "{ exclude: ['docs/**'] }"),
        CONFIG.replace("true", "{ exclude: ['api.py'] }"),
        format!(
            "{CONFIG}overrides:\n  - paths: ['docs/**']\n    rules:\n      missed_edits: false\n"
        ),
    ] {
        let repository = Repository::with_commits(7, PAIR);
        repository.write("archmonitor.yaml", &config);
        repository.commit(&[]);
        repository.edit(&["api.py"]);
        repository.assert_passes();
    }

    let repository = Repository::new();
    let comment = "# archmonitor:ignore-file missed_edits -- follows on its own\n";
    repository.write("client.py", comment);
    repository.commits(7, &["api.py", "client.py"]);
    repository.edit(&["api.py"]);
    repository.assert_passes();
}

#[test]
fn the_change_cannot_turn_it_off() {
    let repository = Repository::with_commits(7, PAIR);
    repository.edit(&["api.py"]);
    repository.write("archmonitor.yaml", &CONFIG.replace("true", "false"));
    let loosened = contains("missed_edits docs/api.md").and(contains("the changed config"));
    repository.check().success().stdout(loosened);
}

/// The project can be a part of the repository. Files outside it are not its business.
#[test]
fn paths_are_those_of_the_project() {
    let repository = Repository::new();
    repository.write("shop/archmonitor.yaml", CONFIG);
    repository.commits(7, &["shop/api.py", "shop/api.md", "README.md"]);
    repository.edit(&["shop/api.py"]);
    let one = contains(missed("api.md", 7, 7, "api.py")).and(contains("1 warning(s)"));
    repository.check_in("shop").success().stdout(one);
}

#[test]
fn a_history_that_cannot_be_read_is_reported() {
    let repository = Repository::with_commits(7, PAIR);
    let tree = repository.git(&["rev-parse", "main~3^{tree}"]);
    let object = format!(".git/objects/{}/{}", &tree[..2], &tree[2..]);
    fs::remove_file(repository.path(&object)).unwrap();
    repository.edit(&["api.py"]);
    let message = "missed_edits - could not read the history: git log failed: ";
    let what_to_do = "  fix: Fix what Git reports, then run the check again.\n";
    let both = contains(message).and(contains(what_to_do));
    repository.check().success().stdout(both);
}

#[test]
fn it_cannot_be_an_error_and_needs_a_base() {
    let repository = Repository::with_commits(1, PAIR);
    let mut command = cargo_bin_cmd!("archmonitor");
    let command = command.current_dir(repository.0.path()).arg("check");
    let note = "missed_edits compares two versions, so it checks nothing without --base";
    let output = command.assert().success().get_output().clone();
    let text = [output.stdout, output.stderr].concat();
    assert!(String::from_utf8_lossy(&text).contains(note));

    let error = CONFIG.replace("true", "{ severity: error }");
    repository.write("archmonitor.yaml", &error);
    let message = "rules.missed_edits.severity cannot be 'error', because this rule only warns";
    repository.check().code(2).stderr(contains(message));
}

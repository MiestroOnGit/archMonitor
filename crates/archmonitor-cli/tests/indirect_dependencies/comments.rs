//! Comments that accept an import on a forbidden path.

use super::*;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::str::contains;
use std::process::Command;

fn ignored(line: &str) -> String {
    format!("{line}  # archmonitor:ignore forbidden_dependencies -- ok\n")
}

#[test]
fn an_accepted_import_does_not_hide_another_way() {
    let ignored = "import short.x  # archmonitor:ignore forbidden_dependencies -- ok\n";
    let mut files = vec![
        ("domain/a.py", ignored),
        ("short/x.py", "import infra.sql\n"),
        ("infra/sql.py", ""),
    ];
    assert!(python(TO_INFRA, &files).is_empty());
    files.push(("domain/c.py", "import long.x\n"));
    files.push(("long/x.py", "import long.y\n"));
    files.push(("long/y.py", "import infra.sql\n"));
    let expected = format!("{REACHES_INFRA} at domain/c.py:1, long/x.py:1, long/y.py:1");
    assert_eq!(python(TO_INFRA, &files), [expected]);
}

#[test]
fn a_comment_on_a_later_import_accepts_the_paths_through_it() {
    for (pair, import) in [(TO_INFRA, "import infra.sql"), (TO_DJANGO, "import django")] {
        let accepted = ignored(import);
        let mut files = vec![
            ("domain/a.py", "import shared.db\n"),
            ("domain/b.py", "import shared.db\n"),
            ("shared/db.py", &*accepted),
            ("infra/sql.py", ""),
        ];
        let rule = format!("forbidden: [{pair}]");
        let report = report(Box::new(lang_python::PythonFrontend), &rule, &files);
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert!(report.notes.is_empty(), "{:?}", report.notes);
        assert_eq!(report.suppressed, 1);
        // Another way there is still found.
        let other = format!("{import}\n");
        files.push(("domain/c.py", "import other.db\n"));
        files.push(("other/db.py", &other));
        let found = python(pair, &files);
        assert_eq!(found.len(), 1);
        assert!(
            found[0].contains("domain/c.py:1, other/db.py:1"),
            "{found:?}"
        );
    }
}

fn python_report(pair: &str, files: &[(&str, &str)]) -> CheckReport {
    let rule = format!("forbidden: [{pair}]");
    report(Box::new(lang_python::PythonFrontend), &rule, files)
}

#[test]
fn every_comment_on_a_path_is_in_use() {
    for (pair, last) in [(TO_INFRA, "import infra.sql"), (TO_DJANGO, "import django")] {
        let (first, middle) = (ignored("import shared.api"), ignored("import shared.db"));
        let last = ignored(last);
        let files = [
            ("domain/a.py", &*first),
            ("shared/api.py", &*middle),
            ("shared/db.py", &*last),
            ("infra/sql.py", ""),
        ];
        let report = python_report(pair, &files);
        assert!(report.findings.is_empty(), "{:?}", report.findings);
        assert!(report.notes.is_empty(), "{:?}", report.notes);
        assert_eq!(report.suppressed, 3);
    }
}

#[test]
fn a_comment_beside_an_open_path_is_in_use() {
    let last = ignored("import django");
    for (open, accepted) in [
        ("domain/a.py", "domain/c.py"),
        ("domain/c.py", "domain/a.py"),
    ] {
        let files = [
            (open, "import other.db\n"),
            (accepted, "import shared.db\n"),
            ("other/db.py", "import django\n"),
            ("shared/db.py", &*last),
        ];
        let report = python_report(TO_DJANGO, &files);
        assert_eq!(report.findings.len(), 1);
        assert!(report.notes.is_empty(), "{:?}", report.notes);
    }
}

#[test]
fn a_comment_on_no_forbidden_path_is_not_in_use() {
    let back = ignored("import features.a.y");
    let files = [
        ("features/a/x.py", "import shared.util\n"),
        ("features/a/y.py", ""),
        ("features/b/z.py", ""),
        ("shared/util.py", &*back),
    ];
    let pair = "{ from: 'features/*', to: 'features/*', indirect: true }";
    let report = python_report(pair, &files);
    assert_eq!(report.suppressed, 0);
    assert!(
        report.notes[0].contains("matches no finding"),
        "{:?}",
        report.notes
    );
}

/// A repository whose branch `main` has `files`.
struct Change(TempDir);

impl Change {
    fn new(files: &[(&str, &str)]) -> Self {
        let change = Self(TempDir::new().unwrap());
        let rule = "forbidden_dependencies:\n    severity: error";
        let config = format!("roots: [.]\nrules:\n  {rule}\n    forbidden: [{TO_INFRA}]\n");
        change.write("archmonitor.yaml", &config);
        change.write("infra/sql.py", "");
        for (path, contents) in files {
            change.write(path, contents);
        }
        change.git(&["init", "-q", "-b", "main"]);
        change.git(&["add", "-A"]);
        change.git(&["commit", "-q", "-m", "state"]);
        change
    }

    fn write(&self, path: &str, contents: &str) {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let user = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut git = Command::new("git");
        let git = git.current_dir(self.0.path()).args(user).args(args);
        assert!(git.status().unwrap().success());
    }

    fn check(&self) -> assert_cmd::assert::Assert {
        let mut check = cargo_bin_cmd!("archmonitor");
        check.current_dir(self.0.path());
        check.args(["check", "--base", "main"]).assert()
    }
}

#[test]
fn a_new_comment_does_not_hide_a_new_path_beside_an_accepted_one() {
    let last = ignored("import infra.sql");
    let files = [
        ("domain/b.py", "import shared.db\n"),
        ("shared/db.py", &*last),
        ("other/db.py", ""),
    ];
    // The new path can be found before or after the old one.
    for file in ["domain/a.py", "domain/c.py"] {
        let change = Change::new(&files);
        change.write(file, "import other.db\n");
        change.write("other/db.py", "import infra.sql\n");
        change.check().code(1);
        change.write("other/db.py", &last);
        let message = contains("a new comment accepts it").count(1);
        change.check().code(1).stdout(message);
    }
}

#[test]
fn comments_may_move_along_a_path_that_was_there() {
    let (first, last) = (ignored("import shared.db"), ignored("import infra.sql"));
    let files = [
        ("domain/a.py", "import shared.db\n"),
        ("domain/b.py", "import shared.db\n"),
        ("shared/db.py", &*last),
    ];
    let change = Change::new(&files);
    // One more comment, then the other way round.
    change.write("domain/a.py", &first);
    change.check().success();
    change.write("domain/b.py", &first);
    change.write("shared/db.py", "import infra.sql\n");
    change.check().success();
    // Without a comment it is new.
    change.write("domain/b.py", "import shared.db\n");
    change.check().code(1);

    let change = Change::new(&[files[0], files[1], ("shared/db.py", "import infra.sql\n")]);
    change.write("shared/db.py", &last);
    change.check().success().stdout(contains("1 suppressed"));
}

#[test]
fn an_old_comment_accepts_the_paths_to_come() {
    let last = ignored("import infra.sql");
    let change = Change::new(&[("shared/db.py", &*last), ("domain/a.py", "")]);
    change.write("domain/a.py", "import shared.db\n");
    change.check().success();
}

#[test]
fn a_renamed_file_keeps_its_comment() {
    let last = ignored("import infra.sql");
    let change = Change::new(&[
        ("domain/a.py", "import shared.db\n"),
        ("shared/db.py", &*last),
    ]);
    change.git(&["mv", "shared/db.py", "shared/store.py"]);
    change.write("domain/a.py", "import shared.store\n");
    change.check().success();
}

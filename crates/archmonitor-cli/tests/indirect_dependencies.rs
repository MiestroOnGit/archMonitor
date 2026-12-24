//! `forbidden_dependencies` pairs with `indirect: true`.

#[path = "indirect_dependencies/files.rs"]
mod files;

use archmonitor_core::{CheckFacade, CheckOptions, CheckReport, Finding, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

const TO_INFRA: &str = "{ from: domain, to: infra, indirect: true }";
const TO_DJANGO: &str = "{ from: domain, external: django, indirect: true }";

fn check(frontend: Box<dyn LanguageFrontend>, rule: &str, files: &[(&str, &str)]) -> Vec<Finding> {
    report(frontend, rule, files).findings
}

fn report(frontend: Box<dyn LanguageFrontend>, rule: &str, files: &[(&str, &str)]) -> CheckReport {
    let dir = TempDir::new().unwrap();
    let roots = if rule.contains("roots:") {
        ""
    } else {
        "roots: [.]\n"
    };
    let config = format!("{roots}rules:\n  forbidden_dependencies:\n    {rule}\n");
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    for (path, contents) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let options = CheckOptions {
        project_root: dir.path().to_path_buf(),
        config_path: None,
        format: OutputFormat::Text,
    };
    CheckFacade::new(vec![frontend]).check(&options).unwrap()
}

/// Each finding with the files and lines on its path.
fn paths(findings: &[Finding]) -> Vec<String> {
    let step = |file: &std::path::Path, line: Option<u32>| {
        format!("{}:{}", file.display(), line.unwrap()).replace('\\', "/")
    };
    let path = |finding: &Finding| {
        let steps = finding.related.iter();
        let steps: Vec<_> = steps.map(|item| step(&item.file, item.line)).collect();
        assert_eq!(
            step(finding.file.as_deref().unwrap(), finding.line),
            steps[0]
        );
        format!("{} at {}", finding.message, steps.join(", "))
    };
    findings.iter().map(path).collect()
}

fn python(pair: &str, files: &[(&str, &str)]) -> Vec<String> {
    let rule = format!("forbidden: [{pair}]");
    paths(&check(Box::new(lang_python::PythonFrontend), &rule, files))
}

const REACHES_INFRA: &str =
    "package domain is forbidden from reaching package infra through other packages (domain -> infra)";

#[test]
fn a_path_through_another_package_is_reported_with_each_import() {
    let files = [
        ("domain/a.py", "import os\nimport shared.api\n"),
        ("shared/api.py", "import shared.db\n"),
        ("shared/db.py", "\nimport infra.sql\n"),
        ("infra/sql.py", ""),
    ];
    let expected = format!("{REACHES_INFRA} at domain/a.py:2, shared/api.py:1, shared/db.py:2");
    assert_eq!(python(TO_INFRA, &files), [expected]);
    assert!(python("{ from: domain, to: infra }", &files).is_empty());
}

#[test]
fn a_file_that_the_path_does_not_enter_does_not_count() {
    let files = [
        ("domain/a.py", "import shared.text\n"),
        ("shared/text.py", ""),
        ("shared/db.py", "import infra.sql\n"),
        ("infra/sql.py", ""),
    ];
    assert!(python(TO_INFRA, &files).is_empty());
}

#[test]
fn the_shortest_path_counts_once_for_each_package() {
    let files = [
        ("domain/a.py", "import long.x\nimport short.x\n"),
        ("domain/b.py", "import short.x\n"),
        ("long/x.py", "import short.x\n"),
        ("short/x.py", "import infra.sql\nimport infra.web.y\n"),
        ("infra/sql.py", "import infra.web.y\n"),
        ("infra/web/y.py", "import domain.a\n"),
    ];
    let web = REACHES_INFRA.replace("package infra ", "package infra/web ");
    assert_eq!(
        python(TO_INFRA, &files),
        [
            format!("{REACHES_INFRA} at domain/a.py:2, short/x.py:1"),
            format!("{web} at domain/a.py:2, short/x.py:2"),
        ]
    );
}

#[test]
fn a_path_is_reported_beside_a_direct_dependency() {
    let files = [
        ("domain/a.py", "import infra.sql\nimport shared.db\n"),
        ("domain/order/b.py", "import domain.a\n"),
        ("shared/db.py", "import infra.sql\n"),
        ("infra/sql.py", ""),
    ];
    let rule = format!("forbidden: [{TO_INFRA}]");
    let findings = check(Box::new(lang_python::PythonFrontend), &rule, &files);
    // The path of `domain/order` leads through `domain`, which has its own finding.
    // Without the direct import, the path would still be there.
    let (direct, indirect) = findings.split_at(1);
    assert!(direct[0].message.contains("depending on package infra"));
    let expected = format!("{REACHES_INFRA} at domain/a.py:2, shared/db.py:1");
    assert_eq!(paths(indirect), [expected]);
}

#[test]
fn a_library_is_found_behind_another_package() {
    let mut files = vec![
        ("domain/a.py", "import shared.db\n"),
        (
            "shared/db.py",
            "import json\nfrom django.db import models\n",
        ),
    ];
    let message = "package domain is forbidden from reaching library django through other packages";
    assert_eq!(
        python(TO_DJANGO, &files),
        [format!("{message} at domain/a.py:1, shared/db.py:2")]
    );
    files.push(("domain/b.py", "import django\n"));
    let rule = format!("forbidden: [{TO_DJANGO}]");
    let findings = check(Box::new(lang_python::PythonFrontend), &rule, &files);
    let (direct, indirect) = findings.split_at(1);
    assert!(direct[0].related.is_empty());
    assert_eq!(paths(indirect).len(), 1);
}

#[test]
fn tests_and_excluded_files_do_not_start_a_path() {
    let files = [
        ("domain/test_a.py", "import shared.db\n"),
        ("domain/main.py", "import shared.db\n"),
        ("shared/db.py", "import infra.sql\n"),
        ("infra/sql.py", ""),
    ];
    let check = |settings: &str| {
        let rule = format!("{settings}\n    forbidden: [{TO_INFRA}]");
        paths(&check(Box::new(lang_python::PythonFrontend), &rule, &files))
    };
    assert_eq!(
        check(""),
        [format!(
            "{REACHES_INFRA} at domain/main.py:1, shared/db.py:1"
        )]
    );
    assert!(check("exclude: [domain/main.py]").is_empty());
    assert_eq!(
        check("exclude: [domain/main.py]\n    skip_tests: false"),
        [format!(
            "{REACHES_INFRA} at domain/test_a.py:1, shared/db.py:1"
        )]
    );
}

#[test]
fn a_path_does_not_go_through_an_excluded_file() {
    let files = [
        ("domain/orm/models.py", "import infra.sql\nimport django\n"),
        (
            "domain/api/a.py",
            "import domain.orm.models\nimport shared.db\n",
        ),
        ("shared/db.py", "import infra.sql\nimport django\n"),
        ("infra/sql.py", ""),
    ];
    for pair in [TO_INFRA, TO_DJANGO] {
        let excluded = "exclude: [domain/orm/models.py, shared/db.py]";
        let rule = format!("{excluded}\n    forbidden: [{pair}]");
        let findings = check(Box::new(lang_python::PythonFrontend), &rule, &files);
        assert!(findings.is_empty(), "{findings:?}");
        // The patterns can name directories, too.
        for excluded in ["domain/orm, shared", "domain/orm/**, shared/**"] {
            let rule = format!(
                "exclude: ['{}']\n    forbidden: [{pair}]",
                excluded.replace(", ", "', '")
            );
            let findings = check(Box::new(lang_python::PythonFrontend), &rule, &files);
            assert!(findings.is_empty(), "{findings:?}");
        }
    }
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
    let ignored =
        |line: &str| format!("{line}  # archmonitor:ignore forbidden_dependencies -- ok\n");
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

#[test]
fn a_way_back_to_the_start_is_no_path() {
    let pair = "{ from: 'features/*', to: 'features/*', indirect: true }";
    let mut files = vec![
        ("features/a/x.py", "import shared.util\n"),
        ("features/a/y.py", ""),
        ("features/b/z.py", ""),
        ("shared/util.py", "import features.a.y\n"),
    ];
    assert!(python(pair, &files).is_empty());
    files[3].1 = "import features.a.y\nimport features.b.z\n";
    let found = python(pair, &files);
    assert_eq!(found.len(), 1);
    assert!(
        found[0].contains("reaching package features/b"),
        "{found:?}"
    );
}

#[test]
fn a_test_in_the_middle_ends_the_path() {
    let files = [
        ("domain/a.py", "import shared.test_db\n"),
        ("shared/test_db.py", "import infra.sql\n"),
        ("infra/sql.py", ""),
    ];
    assert!(python(TO_INFRA, &files).is_empty());
}

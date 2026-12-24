//! `forbidden_dependencies` pairs with `indirect: true`.

use archmonitor_core::{CheckFacade, CheckOptions, Finding, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

const TO_INFRA: &str = "{ from: domain, to: infra, indirect: true }";
const TO_DJANGO: &str = "{ from: domain, external: django, indirect: true }";

fn check(frontend: Box<dyn LanguageFrontend>, rule: &str, files: &[(&str, &str)]) -> Vec<Finding> {
    let dir = TempDir::new().unwrap();
    let config = format!("roots: [.]\nrules:\n  forbidden_dependencies:\n    {rule}\n");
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
    let report = CheckFacade::new(vec![frontend]).check(&options).unwrap();
    report.findings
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
fn a_python_module_brings_its_packages() {
    let mut files = vec![
        ("domain/a.py", "import shared.text\n"),
        ("shared/__init__.py", "import infra.sql\n"),
        ("shared/text.py", ""),
        ("infra/sql.py", ""),
    ];
    let expected = format!("{REACHES_INFRA} at domain/a.py:1, shared/__init__.py:1");
    assert_eq!(python(TO_INFRA, &files), [expected]);
    // The package around both files has run before, whatever `a.py` imports.
    files = vec![
        ("app/domain/a.py", "import app.shared.text\n"),
        ("app/__init__.py", "import app.infra.sql\n"),
        ("app/shared/text.py", ""),
        ("app/infra/sql.py", ""),
    ];
    assert!(python(TO_INFRA, &files).is_empty());
}

#[test]
fn a_header_leads_to_the_file_that_implements_it() {
    let rule = format!("forbidden: [{TO_INFRA}]");
    let files = [
        ("domain/a.c", "#include \"../shared/b.h\"\n"),
        ("shared/b.h", "int b(void);\n"),
        (
            "shared/b.c",
            "#include \"b.h\"\n#include \"../infra/sql.h\"\n",
        ),
        (
            "shared/c.c",
            "#include \"b.h\"\n#include \"../infra/web.h\"\n",
        ),
        ("infra/sql.h", "int s;\n"),
        ("infra/web.h", "int w;\n"),
    ];
    let findings = check(Box::new(lang_c::CFrontend), &rule, &files);
    let expected = format!("{REACHES_INFRA} at domain/a.c:1, shared/b.c:2");
    assert_eq!(paths(&findings), [expected]);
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

#[test]
fn languages_with_imports_between_files_follow_files() {
    let rule = format!("forbidden: [{TO_INFRA}]");
    let typescript = check(
        Box::new(lang_typescript::TypeScriptFrontend),
        &rule,
        &[
            ("domain/a.ts", "import { b } from '../shared';\n"),
            ("shared/index.ts", "export { b } from './b';\n"),
            (
                "shared/b.ts",
                "import '../infra/sql';\nexport const b = 1;\n",
            ),
            ("infra/sql.ts", "export const s = 1;\n"),
        ],
    );
    assert_eq!(
        paths(&typescript),
        [format!(
            "{REACHES_INFRA} at domain/a.ts:1, shared/index.ts:1, shared/b.ts:1"
        )]
    );
    let c = check(
        Box::new(lang_c::CFrontend),
        &rule,
        &[
            ("domain/a.c", "#include \"../shared/b.h\"\n"),
            ("shared/b.h", "#include \"../infra/sql.h\"\n"),
            ("infra/sql.h", "int s;\n"),
        ],
    );
    assert_eq!(
        paths(&c),
        [format!("{REACHES_INFRA} at domain/a.c:1, shared/b.h:1")]
    );
}

#[test]
fn rust_module_declarations_are_no_path() {
    let files = [
        (
            "Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        ),
        (
            "src/lib.rs",
            "mod domain;\nmod infra;\nmod shared;\nfn root() {}\n",
        ),
        ("src/domain.rs", "use crate::shared::S;\npub struct D(S);\n"),
        ("src/shared.rs", "use crate::infra::I;\npub struct S(I);\n"),
        ("src/infra.rs", "pub struct I;\n"),
    ];
    let rule = format!("forbidden: [{TO_INFRA}]");
    let findings = check(Box::new(lang_rust::RustFrontend), &rule, &files);
    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].related.len(), 2);

    let mut apart = files;
    apart[2].1 = "use crate::root;\npub struct D;\n";
    let findings = check(Box::new(lang_rust::RustFrontend), &rule, &apart);
    assert!(findings.is_empty(), "{findings:?}");
}

#[test]
fn languages_without_imports_inside_a_package_follow_packages() {
    let rule = format!("forbidden: [{TO_INFRA}]");
    // `Api` uses `Db` without an import, because they share a package.
    let java = check(
        Box::new(lang_java::JavaFrontend),
        &rule,
        &[
            (
                "domain/A.java",
                "package domain;\nimport shared.Api;\nclass A {}\n",
            ),
            (
                "shared/Api.java",
                "package shared;\npublic class Api { Db db; }\n",
            ),
            (
                "shared/Db.java",
                "package shared;\nimport infra.Sql;\nclass Db {}\n",
            ),
            ("infra/Sql.java", "package infra;\npublic class Sql {}\n"),
        ],
    );
    assert_eq!(
        paths(&java),
        [format!(
            "{REACHES_INFRA} at domain/A.java:2, shared/Db.java:2"
        )]
    );
    let go = check(
        Box::new(lang_go::GoFrontend),
        &rule,
        &[
            ("go.mod", "module app\n"),
            ("domain/a.go", "package domain\n\nimport \"app/shared\"\n"),
            ("shared/api.go", "package shared\n"),
            ("shared/db.go", "package shared\n\nimport \"app/infra\"\n"),
            ("infra/sql.go", "package infra\n"),
        ],
    );
    assert_eq!(
        paths(&go),
        [format!("{REACHES_INFRA} at domain/a.go:3, shared/db.go:3")]
    );
}

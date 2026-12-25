//! Which files an import brings in, in each language.

use super::*;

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
fn a_source_root_is_no_python_package() {
    let files = [
        ("domain/a.py", "import shared.text\n"),
        ("libs/__init__.py", "import infra.sql\n"),
        ("libs/shared/text.py", ""),
        ("infra/sql.py", ""),
    ];
    let rule = format!("forbidden: [{TO_INFRA}]\nroots: [., libs]");
    let rule = rule.replace("\nroots", "\n  no_package_cycles: true\nroots");
    let found = check(Box::new(lang_python::PythonFrontend), &rule, &files);
    assert!(paths(&found).is_empty(), "{found:?}");
}

#[test]
fn a_source_root_can_be_the_package_that_an_import_names() {
    for import in ["import shared.text\n", "from shared import text\n"] {
        let files = [
            ("domain/a.py", import),
            ("shared/__init__.py", "import infra.sql\n"),
            ("shared/text.py", ""),
            ("infra/sql.py", ""),
        ];
        let rule = format!("forbidden: [{TO_INFRA}]\n  no_package_cycles: true");
        let rule = rule + "\nroots: [domain, shared, infra]";
        let found = check(Box::new(lang_python::PythonFrontend), &rule, &files);
        let expected = format!("{REACHES_INFRA} at domain/a.py:1, shared/__init__.py:1");
        assert_eq!(paths(&found), [expected]);
    }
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
fn a_source_elsewhere_with_the_name_of_a_header_is_another_one() {
    let rule = format!("forbidden: [{TO_INFRA}]");
    let found = |header: &str, source: &str| {
        let include = format!("#include \"../{header}\"\n");
        let both = format!("{include}#include \"../infra/sql.h\"\n");
        let files = [
            ("domain/a.c", &*include),
            (header, "int b(void);\n"),
            (source, &*both),
            ("infra/sql.h", "int s;\n"),
        ];
        check(Box::new(lang_c::CFrontend), &rule, &files).len()
    };
    assert_eq!(found("shared/log.h", "tools/log.c"), 0);
    assert_eq!(found("include/log.h", "tools/log.c"), 0);
    assert_eq!(found("include/log.h", "src/log.c"), 1);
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

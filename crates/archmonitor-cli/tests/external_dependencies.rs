//! `forbidden_dependencies` pairs that name a library.

use archmonitor_core::{CheckFacade, CheckOptions, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

fn messages(
    frontend: Box<dyn LanguageFrontend>,
    library: &str,
    files: &[(&str, &str)],
) -> Vec<String> {
    messages_from("**domain", frontend, library, files)
}

fn messages_from(
    from: &str,
    frontend: Box<dyn LanguageFrontend>,
    library: &str,
    files: &[(&str, &str)],
) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let config = format!(
        "roots: [src]\nrules:\n  forbidden_dependencies:\n    forbidden:\n      - from: \"{from}\"\n        external: \"{library}\"\n"
    );
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    for (path, contents) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let report = CheckFacade::new(vec![frontend])
        .check(&CheckOptions {
            project_root: dir.path().to_path_buf(),
            config_path: None,
            format: OutputFormat::Text,
            scip_indexes: Vec::new(),
        })
        .unwrap();
    report
        .findings
        .into_iter()
        .map(|finding| format!("{}: {}", finding.line.unwrap(), finding.message))
        .collect()
}

fn assert_only_line_two(found: &[String]) {
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("2: "), "{found:?}");
}

#[test]
fn each_language_reports_a_forbidden_library() {
    assert_only_line_two(&messages(
        Box::new(lang_java::JavaFrontend),
        "org.springframework",
        &[
            ("src/domain/A.java", "package domain;\nimport org.springframework.web.X;\nimport java.util.List;\nclass A {}\n"),
            ("src/api/B.java", "package api;\nimport org.springframework.web.X;\nclass B {}\n"),
        ],
    ));
    assert_only_line_two(&messages(
        Box::new(lang_csharp::CSharpFrontend),
        "Microsoft.EntityFrameworkCore",
        &[(
            "src/domain/A.cs",
            "using System;\nusing Microsoft.EntityFrameworkCore;\nnamespace domain;\nclass A {}\n",
        )],
    ));
    assert_only_line_two(&messages(
        Box::new(lang_typescript::TypeScriptFrontend),
        "@angular/*",
        &[
            (
                "src/domain/a.ts",
                "import 'angular';\nimport { X } from '@angular/core';\n",
            ),
            ("src/api/b.ts", "import { X } from '@angular/core';\n"),
        ],
    ));
    assert_only_line_two(&messages(
        Box::new(lang_javascript::JavaScriptFrontend),
        "react",
        &[("src/domain/a.js", "import 'react-dom';\nimport 'react';\n")],
    ));
    assert_only_line_two(&messages(
        Box::new(lang_python::PythonFrontend),
        "django",
        &[(
            "src/domain/a.py",
            "import os\nfrom django.db import models\n",
        )],
    ));
    assert_only_line_two(&messages(
        Box::new(lang_cpp::CppFrontend),
        "boost",
        &[(
            "src/domain/a.cpp",
            "#include <vector>\n#include <boost/asio.hpp>\n",
        )],
    ));
    assert_only_line_two(&messages(
        Box::new(lang_c::CFrontend),
        "openssl",
        &[(
            "src/domain/a.c",
            "#include <stdio.h>\n#include <openssl/ssl.h>\n",
        )],
    ));
}

#[test]
fn rust_reports_use_items_and_extern_crates() {
    let found = messages(
        Box::new(lang_rust::RustFrontend),
        "tokio",
        &[
            ("src/lib.rs", "mod domain;\nuse tokio::fs;\n"),
            (
                "src/domain.rs",
                "use std::fs;\nuse tokio::sync::Mutex;\nextern crate tokio;\n",
            ),
        ],
    );
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn library_that_shares_its_first_name_with_the_project_is_reported() {
    assert_only_line_two(&messages(
        Box::new(lang_java::JavaFrontend),
        "com.fasterxml",
        &[(
            "src/com/example/domain/A.java",
            "package com.example.domain;\nimport com.fasterxml.jackson.Mapper;\nclass A {}\n",
        )],
    ));
}

#[test]
fn a_plain_package_name_covers_the_packages_inside_it() {
    let java = "import org.lib.X;\nclass A {}\n";
    for (from, expected) in [
        ("domain", 2),
        ("com.example.domain", 2),
        ("com.example", 3),
        ("**/domain", 1),
        ("**/domain{,/**}", 2),
        ("example.domain", 0),
    ] {
        let found = messages_from(
            from,
            Box::new(lang_java::JavaFrontend),
            "org.lib",
            &[
                (
                    "src/com/example/domain/A.java",
                    &format!("package com.example.domain;\n{java}"),
                ),
                (
                    "src/com/example/domain/order/A.java",
                    &format!("package com.example.domain.order;\n{java}"),
                ),
                (
                    "src/com/example/domains/A.java",
                    &format!("package com.example.domains;\n{java}"),
                ),
            ],
        );
        assert_eq!(found.len(), expected, "{from}: {found:?}");
    }
    let rust = messages_from(
        "domain",
        Box::new(lang_rust::RustFrontend),
        "tokio",
        &[
            ("src/lib.rs", "mod domain;\n"),
            ("src/domain/mod.rs", "mod order;\nuse tokio::fs;\n"),
            ("src/domain/order.rs", "use tokio::fs;\n"),
        ],
    );
    assert_eq!(rust.len(), 2, "{rust:?}");
}

//! Which interfaces `min_interface_implementations` reports for language features
//! that have no class behind them, or hide it.

#[path = "interface_contracts/cpp.rs"]
mod cpp;
#[path = "interface_contracts/csharp.rs"]
mod csharp;
#[path = "interface_contracts/go.rs"]
mod go;
#[path = "interface_contracts/java.rs"]
mod java;
#[path = "interface_contracts/jvm.rs"]
mod jvm;
#[path = "interface_contracts/jvm_names.rs"]
mod jvm_names;
#[path = "interface_contracts/kotlin.rs"]
mod kotlin;
#[path = "interface_contracts/python.rs"]
mod python;
#[path = "interface_contracts/rust.rs"]
mod rust;
#[path = "interface_contracts/typescript.rs"]
mod typescript;

use archmonitor_core::{CheckFacade, CheckOptions, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

struct Case {
    name: &'static str,
    min: u32,
    files: &'static [(&'static str, &'static str)],
    /// The reported contracts in order of their qualified names. The simple name is
    /// enough where it is clear.
    reported: &'static [&'static str],
}

type Frontends = Vec<Box<dyn LanguageFrontend>>;

fn reported(frontends: Frontends, case: &Case) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let config = format!(
        "version: 1\nroots: [src]\nrules:\n  min_interface_implementations: {}\n",
        case.min
    );
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    for (path, contents) in case.files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let report = CheckFacade::new(frontends)
        .check(&CheckOptions {
            project_root: dir.path().to_path_buf(),
            config_path: None,
            format: OutputFormat::Text,
            scip_indexes: Vec::new(),
        })
        .unwrap();
    let names = report.findings.into_iter().filter_map(|it| it.type_name);
    let mut names: Vec<String> = names.collect();
    names.sort();
    names
}

fn is_expected(found: &[String], case: &Case) -> bool {
    let is_named = |(name, expected): (&String, &&str)| {
        name == expected || name.rsplit(['.', ':']).next() == Some(*expected)
    };
    found.len() == case.reported.len() && found.iter().zip(case.reported).all(is_named)
}

fn check(frontends: fn() -> Frontends, cases: &[Case]) {
    let failures: Vec<String> = cases
        .iter()
        .map(|case| (case, reported(frontends(), case)))
        .filter(|(case, found)| !is_expected(found, case))
        .map(|(case, found)| format!("{}: {found:?}, not {:?}", case.name, case.reported))
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn java() {
    check(|| vec![Box::new(lang_java::JavaFrontend)], java::CASES);
}

#[test]
fn csharp() {
    check(
        || vec![Box::new(lang_csharp::CSharpFrontend)],
        csharp::CASES,
    );
}

#[test]
fn kotlin() {
    check(
        || vec![Box::new(lang_kotlin::KotlinFrontend)],
        kotlin::CASES,
    );
}

#[test]
fn typescript() {
    check(
        || vec![Box::new(lang_typescript::TypeScriptFrontend)],
        typescript::CASES,
    );
}

#[test]
fn python() {
    check(
        || vec![Box::new(lang_python::PythonFrontend)],
        python::CASES,
    );
}

#[test]
fn cpp() {
    check(|| vec![Box::new(lang_cpp::CppFrontend)], cpp::CASES);
}

#[test]
fn rust() {
    check(|| vec![Box::new(lang_rust::RustFrontend)], rust::CASES);
}

#[test]
fn go() {
    check(|| vec![Box::new(lang_go::GoFrontend)], go::CASES);
}

#[test]
fn java_and_kotlin_together() {
    let frontends: fn() -> Frontends = || {
        vec![
            Box::new(lang_java::JavaFrontend),
            Box::new(lang_kotlin::KotlinFrontend),
        ]
    };
    check(frontends, jvm::CASES);
    check(frontends, jvm_names::CASES);
    check(frontends, java::CASES);
    check(frontends, kotlin::CASES);
}

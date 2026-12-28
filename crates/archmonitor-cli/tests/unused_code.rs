//! Which functions `no_unused_code` reports in each language.

#[path = "unused_code/c_family.rs"]
mod c_family;
#[path = "unused_code/c_macros.rs"]
mod c_macros;
#[path = "unused_code/csharp.rs"]
mod csharp;
#[path = "unused_code/ecma.rs"]
mod ecma;
#[path = "unused_code/go.rs"]
mod go;
#[path = "unused_code/java.rs"]
mod java;
#[path = "unused_code/jvm.rs"]
mod jvm;
#[path = "unused_code/kotlin.rs"]
mod kotlin;
#[path = "unused_code/python.rs"]
mod python;
#[path = "unused_code/rust.rs"]
mod rust;

use archmonitor_core::{CheckFacade, CheckOptions, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

struct Case {
    name: &'static str,
    files: &'static [(&'static str, &'static str)],
    /// The full declarations in the order of the files.
    reported: &'static [&'static str],
}

type Frontends = Vec<Box<dyn LanguageFrontend>>;

fn reported(frontends: Frontends, case: &Case) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let config = "version: 1\nroots: [src]\nrules:\n  no_unused_code: true\n";
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    for (path, contents) in case.files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let options = CheckOptions {
        project_root: dir.path().to_path_buf(),
        config_path: None,
        format: OutputFormat::Text,
        scip_indexes: Vec::new(),
    };
    let report = CheckFacade::new(frontends).check(&options).unwrap();
    let findings = report.findings.iter();
    let findings = findings.filter(|finding| finding.rule_id == "no_unused_code");
    let names = findings.map(|finding| {
        let name = finding.message.strip_prefix("function ").unwrap();
        name.strip_suffix(" is never used").unwrap().to_string()
    });
    names.collect()
}

fn check(frontends: fn() -> Frontends, cases: &[Case]) {
    let failures: Vec<String> = cases
        .iter()
        .map(|case| (case, reported(frontends(), case)))
        .filter(|(case, found)| found != case.reported)
        .map(|(case, found)| format!("{}: {found:?}, not {:?}", case.name, case.reported))
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn java() {
    check(|| vec![Box::new(lang_java::JavaFrontend)], java::CASES);
}

#[test]
fn kotlin() {
    check(
        || vec![Box::new(lang_kotlin::KotlinFrontend)],
        kotlin::CASES,
    );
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
}

#[test]
fn csharp() {
    check(
        || vec![Box::new(lang_csharp::CSharpFrontend)],
        csharp::CASES,
    );
}

#[test]
fn typescript() {
    check(
        || vec![Box::new(lang_typescript::TypeScriptFrontend)],
        ecma::TYPESCRIPT,
    );
}

#[test]
fn javascript() {
    check(
        || vec![Box::new(lang_javascript::JavaScriptFrontend)],
        ecma::JAVASCRIPT,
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
fn go() {
    check(|| vec![Box::new(lang_go::GoFrontend)], go::CASES);
}

#[test]
fn rust() {
    check(|| vec![Box::new(lang_rust::RustFrontend)], rust::CASES);
}

#[test]
fn c() {
    check(|| vec![Box::new(lang_c::CFrontend)], c_family::C);
    check(|| vec![Box::new(lang_c::CFrontend)], c_macros::C);
}

#[test]
fn cpp() {
    check(|| vec![Box::new(lang_cpp::CppFrontend)], c_family::CPP);
    check(|| vec![Box::new(lang_cpp::CppFrontend)], c_macros::CPP);
}

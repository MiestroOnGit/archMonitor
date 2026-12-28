//! What `max_injected_dependencies` counts in each language. Plain values are left
//! out, and every way to inject a collaborator counts.

#[path = "injected_dependencies/cpp.rs"]
mod cpp;
#[path = "injected_dependencies/csharp.rs"]
mod csharp;
#[path = "injected_dependencies/go.rs"]
mod go;
#[path = "injected_dependencies/java.rs"]
mod java;
#[path = "injected_dependencies/javascript.rs"]
mod javascript;
#[path = "injected_dependencies/kotlin.rs"]
mod kotlin;
#[path = "injected_dependencies/python.rs"]
mod python;
#[path = "injected_dependencies/rust.rs"]
mod rust;
#[path = "injected_dependencies/typescript.rs"]
mod typescript;

use archmonitor_core::{CheckFacade, CheckOptions, OutputFormat};
use archmonitor_plugin_api::LanguageFrontend;
use std::fs;
use tempfile::TempDir;

struct Case {
    name: &'static str,
    source: &'static str,
    /// What the type `Service` injects at its worst site.
    collaborators: u32,
}

/// The number in `type Service injects 3 collaborator(s)`. A limit of 0 reports every
/// type that has any.
fn collaborators(frontend: Box<dyn LanguageFrontend>, file: &str, case: &Case) -> u32 {
    let dir = TempDir::new().unwrap();
    let config = "version: 1\nroots: [src]\nrules:\n  max_injected_dependencies: 0\n";
    fs::write(dir.path().join("archmonitor.yaml"), config).unwrap();
    let manifest = "[package]\nname = \"demo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";
    fs::write(dir.path().join("Cargo.toml"), manifest).unwrap();
    fs::write(dir.path().join("go.mod"), "module example.com/demo\n").unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::write(dir.path().join("src").join(file), case.source).unwrap();
    let report = CheckFacade::new(vec![frontend])
        .check(&CheckOptions {
            project_root: dir.path().to_path_buf(),
            config_path: None,
            format: OutputFormat::Text,
            scip_indexes: Vec::new(),
        })
        .unwrap();
    let is_service = |name: &str| name.rsplit(['.', ':']).next() == Some("Service");
    let mut findings = report.findings.iter();
    let found = findings.find(|it| it.type_name.as_deref().is_some_and(is_service));
    found.map_or(0, |finding| {
        let (_, count) = finding.message.split_once(" injects ").unwrap();
        count.split(' ').next().unwrap().parse().unwrap()
    })
}

fn check(frontend: fn() -> Box<dyn LanguageFrontend>, file: &str, cases: &[Case]) {
    let failures: Vec<String> = cases
        .iter()
        .map(|case| (case, collaborators(frontend(), file, case)))
        .filter(|(case, found)| *found != case.collaborators)
        .map(|(case, found)| format!("{}: {found}, not {}", case.name, case.collaborators))
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn java() {
    let frontend = || Box::new(lang_java::JavaFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "Service.java", java::CASES);
}

#[test]
fn csharp() {
    let frontend = || Box::new(lang_csharp::CSharpFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "Service.cs", csharp::CASES);
}

#[test]
fn kotlin() {
    let frontend = || Box::new(lang_kotlin::KotlinFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "Service.kt", kotlin::CASES);
}

#[test]
fn typescript() {
    let frontend = || Box::new(lang_typescript::TypeScriptFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "service.ts", typescript::CASES);
}

#[test]
fn javascript() {
    let frontend = || Box::new(lang_javascript::JavaScriptFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "service.js", javascript::CASES);
}

#[test]
fn python() {
    let frontend = || Box::new(lang_python::PythonFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "service.py", python::CASES);
}

#[test]
fn cpp() {
    let frontend = || Box::new(lang_cpp::CppFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "service.cpp", cpp::CASES);
}

#[test]
fn rust() {
    let frontend = || Box::new(lang_rust::RustFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "lib.rs", rust::CASES);
}

#[test]
fn go() {
    let frontend = || Box::new(lang_go::GoFrontend) as Box<dyn LanguageFrontend>;
    check(frontend, "service.go", go::CASES);
}

mod common;

use archmonitor_plugin_api::{slash_path, LanguageFrontend, LanguageId, TypeKind};
use common::{extract, source};
use lang_java::JavaFrontend;

fn type_named<'a>(
    facts: &'a archmonitor_plugin_api::LanguageFacts,
    name: &str,
) -> &'a archmonitor_plugin_api::TypeFact {
    facts
        .types
        .iter()
        .find(|ty| ty.name == name || ty.qualified_name == name)
        .unwrap_or_else(|| panic!("missing type {name} in {:?}", facts.types))
}

#[test]
fn extracts_function_metrics() {
    let facts = extract(vec![source(
        "src/App.java",
        "class App { int work(int n) { if (n > 0 && n < 3) { return n; } return 0; } }",
    )]);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}

#[test]
fn frontend_identity() {
    let frontend = JavaFrontend;
    assert_eq!(frontend.id(), LanguageId::java());
    assert_eq!(frontend.file_extensions(), &["java"]);
}

#[test]
fn extracts_packages_and_default_package() {
    let facts = extract(vec![
        source(
            "src/com/example/api/Greeter.java",
            "package com.example.api;\npublic interface Greeter {}\n",
        ),
        source("Loose.java", "public class Loose {}\n"),
    ]);

    let api = facts
        .packages
        .iter()
        .find(|pkg| pkg.name == "com.example.api")
        .expect("api package");
    assert_eq!(api.id.as_str(), "java:com.example.api");
    assert_eq!(
        api.parent.as_ref().map(|id| id.as_str()),
        Some("java:com.example")
    );
    assert!(facts.packages.iter().any(|pkg| pkg.name == "com.example"));
    assert!(facts.packages.iter().any(|pkg| pkg.name == "com"));

    let default_pkg = facts
        .packages
        .iter()
        .find(|pkg| pkg.name.is_empty())
        .expect("default package");
    assert_eq!(default_pkg.id.as_str(), "java:");
    assert!(default_pkg
        .files
        .iter()
        .any(|path| slash_path(path) == "Loose.java"));

    let greeter = type_named(&facts, "Greeter");
    assert_eq!(greeter.kind, TypeKind::Interface);
    assert!(greeter.is_contract);
    assert!(!greeter.is_concrete);
    assert_eq!(greeter.qualified_name, "com.example.api.Greeter");
    assert_eq!(greeter.line, 2);
    assert_eq!(
        slash_path(&greeter.file),
        "src/com/example/api/Greeter.java"
    );
}

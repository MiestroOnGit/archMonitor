//! A type that two source trees declare, as the modules or flavors of a build do.

mod common;

use archmonitor_plugin_api::LanguageFacts;
use common::{extract, source};

const PORT: &str = "package com.acme.api;\npublic interface Port { int LIMIT = 1; void run(); }\n";

/// `modB/PortImpl.java -> modA/Port.java` for each implementation.
fn implementations(facts: &LanguageFacts) -> Vec<String> {
    let file = |id: &archmonitor_plugin_api::TypeId| {
        let ty = facts.types.iter().find(|ty| &ty.id == id).unwrap();
        ty.file.to_string_lossy().replace("/com/acme", "")
    };
    let found = facts.implementations.iter();
    let mut found: Vec<String> = found
        .map(|item| format!("{} -> {}", file(&item.implementor), file(&item.contract)))
        .collect();
    found.sort();
    found
}

fn edges(facts: &LanguageFacts) -> Vec<(u32, &str)> {
    let edges = facts.edges.iter();
    edges
        .map(|edge| (edge.line, edge.to_package.as_str()))
        .collect()
}

/// `Port` in the trees `modA` and `modB`, and one more file.
fn with_port_in_two_trees(file: &str, code: &str) -> LanguageFacts {
    extract(vec![
        source("modA/com/acme/api/Port.java", PORT),
        source("modB/com/acme/api/Port.java", PORT),
        source(file, code),
    ])
}

#[test]
fn an_import_of_a_type_in_two_source_trees_is_a_dependency() {
    let facts = with_port_in_two_trees(
        "modB/com/acme/impl/PortImpl.java",
        "package com.acme.impl;\nimport com.acme.api.Port;\nimport static com.acme.api.Port.LIMIT;\nimport static com.acme.api.Port.*;\npublic class PortImpl implements Port { public void run() {} }\n",
    );
    assert_eq!(facts.unresolved, []);
    let api = "java:com.acme.api";
    assert_eq!(edges(&facts), [(2, api), (3, api), (4, api)]);
    // The source does not show which copy a build uses.
    assert!(facts.edges.iter().all(|edge| edge.to_file.is_none()));
    assert_eq!(
        implementations(&facts),
        [
            "modB/impl/PortImpl.java -> modA/api/Port.java",
            "modB/impl/PortImpl.java -> modB/api/Port.java"
        ]
    );
}

#[test]
fn every_copy_of_a_contract_is_implemented() {
    for (file, code) in [
        (
            "modB/com/acme/impl/Wild.java",
            "package com.acme.impl;\nimport com.acme.api.*;\nclass Wild implements Port { public void run() {} }\n",
        ),
        (
            "modB/com/acme/impl/Full.java",
            "package com.acme.impl;\nclass Full implements com.acme.api.Port { public void run() {} }\n",
        ),
        (
            "modC/com/acme/api/Base.java",
            "package com.acme.api;\nabstract class Base implements Port {}\n",
        ),
    ] {
        let facts = with_port_in_two_trees(file, code);
        let from = file.replace("/com/acme", "");
        let both = ["modA", "modB"].map(|tree| format!("{from} -> {tree}/api/Port.java"));
        assert_eq!(implementations(&facts), both, "{file}");
    }
}

/// A copy beside the code lies in the same source tree, so a build takes it.
#[test]
fn a_copy_in_the_directory_of_the_code_wins_over_the_others() {
    let facts = with_port_in_two_trees(
        "modB/com/acme/api/Base.java",
        "package com.acme.api;\nabstract class Base implements Port {}\n",
    );
    assert_eq!(
        implementations(&facts),
        ["modB/api/Base.java -> modB/api/Port.java"]
    );

    // Exercises often repeat their types in each directory, outside any package.
    let shape = "interface Shape {}\n";
    let circle = "class Circle implements Shape {}\n";
    let facts = extract(vec![
        source("week1/Shape.java", shape),
        source("week1/Circle.java", circle),
        source("week2/Shape.java", shape),
        source("week2/Circle.java", circle),
    ]);
    let own = |week: &str| format!("{week}/Circle.java -> {week}/Shape.java");
    assert_eq!(implementations(&facts), [own("week1"), own("week2")]);
}

/// A copy in the file of the code is the one that the code means.
#[test]
fn a_type_in_the_same_file_wins_over_its_copies() {
    let code = "package com.acme.jobs;\npublic class Jobs {\n  interface Task {}\n  static class Mail implements Task {}\n}\ninterface Step {}\nclass First implements Step {}\n";
    let facts = extract(vec![
        source("free/com/acme/jobs/Jobs.java", code),
        source("paid/com/acme/jobs/Jobs.java", code),
    ]);
    let own = |tree: &str| format!("{tree}/jobs/Jobs.java -> {tree}/jobs/Jobs.java");
    assert_eq!(
        implementations(&facts),
        [own("free"), own("free"), own("paid"), own("paid")]
    );
}

/// `a.b.C` is a class of the package `a.b` here, and one inside the class `a.b`
/// there. Nothing tells which of them a name means, so neither is implemented.
#[test]
fn a_name_that_two_packages_declare_is_not_a_copy() {
    let facts = extract(vec![
        source("x/a/b/C.java", "package a.b;\npublic interface C {}\n"),
        source(
            "y/a/b.java",
            "package a;\npublic class b { public interface C {} }\n",
        ),
        source(
            "z/app/Use.java",
            "package app;\nimport a.b.C;\nclass Use implements C {}\n",
        ),
    ]);
    assert_eq!(edges(&facts), [(2, "java:a")]);
    assert_eq!(implementations(&facts), [] as [&str; 0]);
}

/// Local classes of two methods share their qualified name in one file. They are
/// two types and not the copies of one.
#[test]
fn local_classes_with_one_name_are_not_copies() {
    let facts = extract(vec![source(
        "src/app/Jobs.java",
        "package app;\nclass Jobs {\n  void a() {\n    abstract class Step {}\n    class First extends Step {}\n  }\n  void b() {\n    abstract class Step {}\n  }\n}\n",
    )]);
    assert_eq!(implementations(&facts), [] as [&str; 0]);
}

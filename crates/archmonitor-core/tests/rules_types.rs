#[path = "common/concrete.rs"]
mod concrete;
#[path = "common/edges.rs"]
mod edges;
#[path = "common/packages.rs"]
mod packages;
#[path = "common/policy.rs"]
mod policy;
#[path = "common/yaml.rs"]
mod yaml;

use archmonitor_core::{ArchGraph, RuleValue};
use archmonitor_plugin_api::{LanguageId, PackageId, TypeId, TypeKind};
use concrete::{graph_type, insert_type};
use edges::edge;
use packages::{insert_package, package};
use policy::{evaluate, findings_for, policies_from_values};
use std::path::Path;
use yaml::load_yaml;

#[test]
fn no_nested_types_honors_allow_static_nested_and_excludes() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "export", "export", None, &["CsvReader.java"]),
    );
    let mut nested = graph_type(
        &java,
        "export",
        "CsvReader.java",
        "CsvReader.ParseState",
        20,
        TypeKind::Class,
    );
    nested.is_nested = true;
    nested.is_static_nested = true;
    nested.parent_type = Some(TypeId::new(&java, "CsvReader.java", "CsvReader", 1));
    insert_type(&mut graph, nested);

    let mut local = graph_type(
        &java,
        "export",
        "CsvReader.java",
        "LocalHelper",
        40,
        TypeKind::Class,
    );
    local.is_nested = true;
    local.nested_in_function = true;
    insert_type(&mut graph, local);

    let (_dir, deny) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types:
    allow_static_nested: false
"#,
    );
    let findings = findings_for(evaluate(&graph, &deny), "no_nested_types");
    assert_eq!(findings.len(), 2);

    let (_dir, allow) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types:
    allow_static_nested: true
"#,
    );
    let findings = findings_for(evaluate(&graph, &allow), "no_nested_types");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].type_name.as_deref(), Some("LocalHelper"));

    let (_dir, excluded) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types:
    exclude: ["**/*CsvReader.java"]
"#,
    );
    assert!(findings_for(evaluate(&graph, &excluded), "no_nested_types").is_empty());
}

#[test]
fn rust_nested_modules_are_packages_not_nested_types() {
    let rust = LanguageId::rust();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&rust, "crate", "src", None, &["src/lib.rs"]),
    );
    insert_package(
        &mut graph,
        package(
            &rust,
            "crate::api",
            "src/api",
            Some(PackageId::new(&rust, "crate")),
            &["src/api/mod.rs"],
        ),
    );
    insert_type(
        &mut graph,
        graph_type(
            &rust,
            "crate::api",
            "src/api/mod.rs",
            "Client",
            1,
            TypeKind::Struct,
        ),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  no_nested_types: true
"#,
    );
    assert!(findings_for(evaluate(&graph, &policies), "no_nested_types").is_empty());
}

#[test]
fn no_production_depends_on_test_flags_production_edges_into_test_paths() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &java,
            "main",
            "src/main/java",
            None,
            &["src/main/java/App.java"],
        ),
    );
    insert_package(
        &mut graph,
        package(
            &java,
            "test",
            "src/test/java",
            None,
            &["src/test/java/AppTest.java"],
        ),
    );
    graph.edges = vec![
        edge(
            &java,
            "main",
            "src/main/java/App.java",
            "test",
            Some("src/test/java/AppTest.java"),
            5,
        ),
        edge(
            &java,
            "test",
            "src/test/java/AppTest.java",
            "main",
            Some("src/main/java/App.java"),
            6,
        ),
    ];
    let policies =
        policies_from_values(&[("no_production_depends_on_test", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_production_depends_on_test");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].file.as_deref(),
        Some(Path::new("src/main/java/App.java"))
    );
    assert_eq!(findings[0].line, Some(5));
}

#[test]
fn test_paths_replace_the_naming_habits() {
    let python = LanguageId::python();
    let mut graph = ArchGraph::default();
    let files = ["shop/order.py", "shop/check_order.py", "shop/test_bench.py"];
    insert_package(&mut graph, package(&python, "shop", "shop", None, &files));
    insert_package(
        &mut graph,
        package(&python, "qa", "qa", None, &["qa/fakes.py"]),
    );
    let import = |from: &str, to: &str, target: &str, line: u32| {
        edge(&python, "shop", from, to, Some(target), line)
    };
    graph.edges = vec![
        import("shop/order.py", "qa", "qa/fakes.py", 1),
        import("shop/check_order.py", "qa", "qa/fakes.py", 2),
        import("shop/order.py", "shop", "shop/check_order.py", 3),
        import("shop/order.py", "shop", "shop/test_bench.py", 4),
    ];
    let lines = |yaml: &str| -> Vec<Option<u32>> {
        let (_dir, policies) = load_yaml(yaml);
        findings_for(evaluate(&graph, &policies), "no_production_depends_on_test")
            .iter()
            .map(|finding| finding.line)
            .collect()
    };
    let by_habit = "rules:\n  no_production_depends_on_test: true\n";
    assert_eq!(lines(by_habit), [Some(4)]);

    let by_glob =
        "rules:\n  no_production_depends_on_test:\n    test_paths: [\"qa/**\", \"check_*.py\"]\n";
    assert_eq!(lines(by_glob), [Some(1), Some(3)]);

    let for_python = "rules:\n  no_production_depends_on_test: true\noverrides:\n  - languages: [python]\n    rules:\n      no_production_depends_on_test:\n        test_paths: [\"qa/**\"]\n";
    assert_eq!(lines(for_python), [Some(1), Some(2)]);
}

#[test]
fn forbidden_dependencies_match_package_name_or_path_globs() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "ui", "src/ui", None, &["src/ui/App.java"]),
    );
    insert_package(
        &mut graph,
        package(&java, "db", "src/db", None, &["src/db/Repo.java"]),
    );
    graph.edges = vec![edge(
        &java,
        "ui",
        "src/ui/App.java",
        "db",
        Some("src/db/Repo.java"),
        9,
    )];
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  forbidden_dependencies:
    forbidden:
      - from: "src/ui/**"
        to: "src/db/**"
"#,
    );
    let findings = findings_for(evaluate(&graph, &policies), "forbidden_dependencies");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("ui"));
    assert_eq!(findings[0].line, Some(9));
}

#[test]
fn max_types_per_package_counts_types_including_nested() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "export", "export", None, &["CsvReader.java"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "export",
            "CsvReader.java",
            "CsvReader",
            1,
            TypeKind::Class,
        ),
    );
    let mut nested = graph_type(
        &java,
        "export",
        "CsvReader.java",
        "ParseState",
        8,
        TypeKind::Enum,
    );
    nested.is_nested = true;
    insert_type(&mut graph, nested);

    let pass = policies_from_values(&[("max_types_per_package", RuleValue::Number(2))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_types_per_package").is_empty());
    let fail = policies_from_values(&[("max_types_per_package", RuleValue::Number(1))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_types_per_package");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("export"));
}

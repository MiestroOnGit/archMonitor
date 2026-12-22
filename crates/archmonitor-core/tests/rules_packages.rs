#[path = "common/children.rs"]
mod children;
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

use archmonitor_core::{ArchGraph, ResolvedEdge, RuleValue};
use archmonitor_plugin_api::{InjectionFact, InjectionSite, LanguageId, PackageId, TypeId};
use children::attach_children;
use concrete::{graph_type, insert_type};
use edges::edge;
use packages::{insert_package, package};
use policy::{evaluate, findings_for, policies_from_values};
use std::path::PathBuf;
use yaml::load_yaml;

#[test]
fn max_package_width_counts_subpackages_and_direct_source_modules() {
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &ts,
            "src",
            "src",
            None,
            &["src/a.ts", "src/b.ts", "src/c.ts"],
        ),
    );
    insert_package(
        &mut graph,
        package(
            &ts,
            "src/lib",
            "src/lib",
            Some(PackageId::new(&ts, "src")),
            &["src/lib/index.ts"],
        ),
    );
    attach_children(&mut graph);

    let pass = policies_from_values(&[("max_package_width", RuleValue::Number(4))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_package_width").is_empty());

    let fail = policies_from_values(&[("max_package_width", RuleValue::Number(3))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_package_width");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("src"));
    assert!(findings[0].message.contains("width 4"));
}

#[test]
fn max_package_width_honors_language_override() {
    let java = LanguageId::java();
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &java,
            "backend",
            "backend",
            None,
            &["A.java", "B.java", "C.java"],
        ),
    );
    insert_package(
        &mut graph,
        package(&ts, "frontend", "frontend", None, &["a.ts", "b.ts", "c.ts"]),
    );
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  max_package_width: 2
overrides:
  - languages: [typescript]
    rules:
      max_package_width: 15
"#,
    );
    let findings = findings_for(evaluate(&graph, &policies), "max_package_width");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("backend"));
}

#[test]
fn max_package_depth_counts_nesting_from_source_root() {
    let rust = LanguageId::rust();
    let mut graph = ArchGraph::default();
    let names = ["crate", "crate::a", "crate::a::b", "crate::a::b::c"];
    for (index, name) in names.iter().enumerate() {
        let parent = if index == 0 {
            None
        } else {
            Some(PackageId::new(&rust, names[index - 1]))
        };
        insert_package(
            &mut graph,
            package(&rust, name, name, parent, &[&format!("{name}.rs")]),
        );
    }
    attach_children(&mut graph);

    let pass = policies_from_values(&[("max_package_depth", RuleValue::Number(3))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_package_depth").is_empty());

    let fail = policies_from_values(&[("max_package_depth", RuleValue::Number(2))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_package_depth");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("crate::a::b::c"));
}

fn watch_together_graph(java: &LanguageId) -> ArchGraph {
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(java, "svc", "svc", None, &["WatchTogetherService.java"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            java,
            "svc",
            "WatchTogetherService.java",
            "WatchTogetherService",
            10,
            archmonitor_plugin_api::TypeKind::Class,
        ),
    );
    let ty = TypeId::new(
        java,
        "WatchTogetherService.java",
        "WatchTogetherService",
        10,
    );
    graph.injections = vec![
        InjectionFact {
            type_id: ty.clone(),
            site: InjectionSite::Constructor,
            collaborator_count: 7,
            collaborators: vec!["a".into(); 7],
            file: PathBuf::from("WatchTogetherService.java"),
            line: 12,
        },
        InjectionFact {
            type_id: ty,
            site: InjectionSite::Field,
            collaborator_count: 2,
            collaborators: vec!["b".into(), "c".into()],
            file: PathBuf::from("WatchTogetherService.java"),
            line: 8,
        },
    ];
    graph
}

#[test]
fn max_injected_dependencies_adds_field_injection_to_constructor_budget() {
    let java = LanguageId::java();
    let graph = watch_together_graph(&java);

    let pass = policies_from_values(&[("max_injected_dependencies", RuleValue::Number(9))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_injected_dependencies").is_empty());

    let fail = policies_from_values(&[("max_injected_dependencies", RuleValue::Number(8))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_injected_dependencies");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].type_name.as_deref(),
        Some("WatchTogetherService")
    );
    assert_eq!(findings[0].line, Some(12));
    assert!(findings[0].message.contains("injects 9"));
}

#[test]
fn package_dependency_direction_enforces_ordered_layers_and_may_depend_on() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    for name in ["web", "domain", "persistence"] {
        insert_package(
            &mut graph,
            package(&java, name, name, None, &[&format!("{name}.java")]),
        );
    }
    graph.edges = vec![
        edge(&java, "web", "web.java", "domain", Some("domain.java"), 3),
        edge(
            &java,
            "persistence",
            "persistence.java",
            "web",
            Some("web.java"),
            4,
        ),
    ];

    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  package_dependency_direction:
    layers: [web, domain, persistence]
"#,
    );
    let findings = findings_for(evaluate(&graph, &policies), "package_dependency_direction");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("persistence"));
    assert_eq!(findings[0].line, Some(4));

    let (_dir, explicit) = load_yaml(
        r#"
version: 1
rules:
  package_dependency_direction:
    may_depend_on:
      web: [domain]
      domain: [persistence]
      persistence: []
"#,
    );
    let findings = findings_for(evaluate(&graph, &explicit), "package_dependency_direction");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("persistence"));
}

#[test]
fn direction_and_cycle_rules_skip_unresolved_targets() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "web", "web", None, &["web.java"]),
    );
    graph.edges = vec![ResolvedEdge {
        from_package: PackageId::new(&java, "web"),
        from_file: PathBuf::from("web.java"),
        to_package: PackageId::new(&java, "missing"),
        to_file: None,
        line: 2,
        raw_target: "missing".into(),
        in_test: false,
        type_only: false,
    }];
    let (_dir, policies) = load_yaml(
        r#"
version: 1
rules:
  package_dependency_direction:
    layers: [web, domain]
  no_package_cycles: true
  no_internal_imports: true
  forbidden_dependencies:
    forbidden:
      - from: web
        to: missing
"#,
    );
    let findings = evaluate(&graph, &policies);
    assert!(findings_for(findings.clone(), "package_dependency_direction").is_empty());
    assert!(findings_for(findings.clone(), "no_package_cycles").is_empty());
    assert!(findings_for(findings.clone(), "no_internal_imports").is_empty());
    assert!(findings_for(findings.clone(), "forbidden_dependencies").is_empty());
}

#[test]
fn no_package_cycles_reports_multi_package_cycles_and_ignores_self_edges() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(&mut graph, package(&java, "a", "a", None, &["A.java"]));
    insert_package(&mut graph, package(&java, "b", "b", None, &["B.java"]));
    graph.edges = vec![
        edge(&java, "a", "A.java", "b", Some("B.java"), 1),
        edge(&java, "b", "B.java", "a", Some("A.java"), 2),
        edge(&java, "a", "A.java", "a", Some("A.java"), 3),
    ];
    let policies = policies_from_values(&[("no_package_cycles", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_package_cycles");
    assert_eq!(findings.len(), 1);
    assert!(findings[0].message.contains("a"));
    assert!(findings[0].message.contains("b"));
}

#[test]
fn max_package_fan_out_counts_distinct_foreign_packages() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    for name in ["app", "a", "b", "c"] {
        insert_package(
            &mut graph,
            package(&java, name, name, None, &[&format!("{name}.java")]),
        );
    }
    graph.edges = vec![
        edge(&java, "app", "app.java", "a", Some("a.java"), 1),
        edge(&java, "app", "app.java", "a", Some("a.java"), 2),
        edge(&java, "app", "app.java", "b", Some("b.java"), 3),
        edge(&java, "app", "app.java", "c", Some("c.java"), 4),
        edge(&java, "app", "app.java", "app", Some("app.java"), 5),
    ];
    let pass = policies_from_values(&[("max_package_fan_out", RuleValue::Number(3))]);
    assert!(findings_for(evaluate(&graph, &pass), "max_package_fan_out").is_empty());
    let fail = policies_from_values(&[("max_package_fan_out", RuleValue::Number(2))]);
    let findings = findings_for(evaluate(&graph, &fail), "max_package_fan_out");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("app"));
}

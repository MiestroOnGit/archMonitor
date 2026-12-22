#[path = "common/implementations.rs"]
mod implementations;
#[path = "common/packages.rs"]
mod packages;
#[path = "common/policy.rs"]
mod policy;
#[path = "common/types.rs"]
mod types;

use archmonitor_core::{ArchGraph, RuleValue, Severity};
use archmonitor_plugin_api::{LanguageId, TypeKind};
use implementations::implementation;
use packages::{insert_package, package};
use policy::{evaluate, findings_for, policies_from_values};
use std::path::Path;
use types::{graph_type, insert_type, TypeRole};

fn insert_role(
    graph: &mut ArchGraph,
    language: &LanguageId,
    file: &str,
    name: &str,
    kind: TypeKind,
    role: TypeRole,
) {
    insert_type(
        graph,
        graph_type(language, "api", file, name, 1, kind, role),
    );
}

fn transitive_implementation_graph(java: &LanguageId) -> ArchGraph {
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(java, "api", "api", None, &["Port.java"]),
    );
    insert_role(
        &mut graph,
        java,
        "Port.java",
        "Port",
        TypeKind::Interface,
        TypeRole::Contract,
    );
    insert_role(
        &mut graph,
        java,
        "ApiRequester.java",
        "ApiRequester",
        TypeKind::AbstractClass,
        TypeRole::Contract,
    );
    insert_role(
        &mut graph,
        java,
        "TvDbRequester.java",
        "TvDbRequester",
        TypeKind::Class,
        TypeRole::Concrete,
    );
    insert_role(
        &mut graph,
        java,
        "TheMovieDbRequester.java",
        "TheMovieDbRequester",
        TypeKind::Class,
        TypeRole::Concrete,
    );
    graph.implementations = vec![
        implementation(
            java,
            "ApiRequester.java",
            "ApiRequester",
            1,
            "Port.java",
            "Port",
            1,
        ),
        implementation(
            java,
            "TvDbRequester.java",
            "TvDbRequester",
            1,
            "ApiRequester.java",
            "ApiRequester",
            1,
        ),
        implementation(
            java,
            "TheMovieDbRequester.java",
            "TheMovieDbRequester",
            1,
            "ApiRequester.java",
            "ApiRequester",
            1,
        ),
    ];
    graph
}

#[test]
fn min_interface_implementations_counts_only_concrete_and_transitive() {
    let java = LanguageId::java();
    let graph = transitive_implementation_graph(&java);
    let policies = policies_from_values(&[("min_interface_implementations", RuleValue::Number(2))]);
    let findings = evaluate(&graph, &policies);
    assert!(
        findings_for(findings.clone(), "min_interface_implementations")
            .iter()
            .all(|finding| finding.type_name.as_deref() != Some("Port")),
        "Port should see two concrete descendants through abstract ApiRequester: {findings:?}"
    );
    let abstract_findings: Vec<_> = findings_for(findings.clone(), "min_interface_implementations")
        .into_iter()
        .filter(|finding| finding.type_name.as_deref() == Some("ApiRequester"))
        .collect();
    assert!(
        abstract_findings.is_empty(),
        "ApiRequester has two concrete implementors"
    );
}

#[test]
fn min_interface_implementations_flags_too_few_concrete_types() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "api", "api", None, &["Port.java"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "Port.java",
            "Port",
            4,
            TypeKind::Interface,
            TypeRole::Contract,
        ),
    );
    insert_type(
        &mut graph,
        graph_type(
            &java,
            "api",
            "AbstractPort.java",
            "AbstractPort",
            2,
            TypeKind::AbstractClass,
            TypeRole::Neither,
        ),
    );
    graph.implementations = vec![implementation(
        &java,
        "AbstractPort.java",
        "AbstractPort",
        2,
        "Port.java",
        "Port",
        4,
    )];

    let policies = policies_from_values(&[("min_interface_implementations", RuleValue::Number(1))]);
    let findings = findings_for(evaluate(&graph, &policies), "min_interface_implementations");
    assert_eq!(findings.len(), 1);
    let finding = &findings[0];
    assert_eq!(finding.severity, Severity::Warn);
    assert_eq!(finding.file.as_deref(), Some(Path::new("Port.java")));
    assert_eq!(finding.line, Some(4));
    assert_eq!(finding.type_name.as_deref(), Some("Port"));
    assert_eq!(finding.package.as_deref(), Some("api"));
}

#[test]
fn javascript_and_c_graphs_without_contracts_emit_no_interface_findings() {
    for language in [LanguageId::javascript(), LanguageId::c()] {
        let mut graph = ArchGraph::default();
        insert_package(
            &mut graph,
            package(&language, "src", "src", None, &["index.js"]),
        );
        insert_type(
            &mut graph,
            graph_type(
                &language,
                "src",
                "index.js",
                "Widget",
                1,
                TypeKind::Class,
                TypeRole::Concrete,
            ),
        );
        let policies =
            policies_from_values(&[("min_interface_implementations", RuleValue::Number(1))]);
        assert!(
            findings_for(evaluate(&graph, &policies), "min_interface_implementations").is_empty()
        );
    }
}

#[test]
fn javascript_contracts_are_skipped_even_if_marked() {
    let js = LanguageId::javascript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&js, "src", "src", None, &["src/port.js"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &js,
            "src",
            "src/port.js",
            "Port",
            1,
            TypeKind::Interface,
            TypeRole::Contract,
        ),
    );
    let policies = policies_from_values(&[("min_interface_implementations", RuleValue::Number(1))]);
    assert!(findings_for(evaluate(&graph, &policies), "min_interface_implementations").is_empty());
}

/// `impl Port for u8`: the project does not declare `u8`, but it implements `Port`.
#[test]
fn an_implementor_outside_the_project_counts_as_concrete() {
    let rust = LanguageId::rust();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&rust, "demo", "src", None, &["src/lib.rs"]),
    );
    insert_type(
        &mut graph,
        graph_type(
            &rust,
            "demo",
            "src/lib.rs",
            "Port",
            1,
            TypeKind::Trait,
            TypeRole::Contract,
        ),
    );
    graph.implementations = vec![implementation(
        &rust,
        "src/lib.rs",
        "u8",
        2,
        "src/lib.rs",
        "Port",
        1,
    )];
    let found = |min| {
        let rules = [("min_interface_implementations", RuleValue::Number(min))];
        let findings = evaluate(&graph, &policies_from_values(&rules));
        findings_for(findings, "min_interface_implementations").len()
    };
    assert_eq!(found(1), 0);
    assert_eq!(found(2), 1);
}

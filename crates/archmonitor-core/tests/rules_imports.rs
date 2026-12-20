#[path = "common/children.rs"]
mod children;
#[path = "common/edges.rs"]
mod edges;
#[path = "common/packages.rs"]
mod packages;
#[path = "common/policy.rs"]
mod policy;

use archmonitor_core::{ArchGraph, RuleValue};
use archmonitor_plugin_api::{LanguageId, PackageId};
use children::attach_children;
use edges::edge;
use packages::{insert_package, package};
use policy::{evaluate, findings_for, policies_from_values};
use std::path::Path;

#[test]
fn no_internal_imports_allows_public_entries_and_fully_public_packages() {
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&ts, "app", "src/app", None, &["src/app/main.ts"]),
    );
    insert_package(
        &mut graph,
        package(
            &ts,
            "api",
            "src/api",
            None,
            &["src/api/index.ts", "src/api/http.ts"],
        ),
    );
    insert_package(
        &mut graph,
        package(&ts, "legacy", "src/legacy", None, &["src/legacy/old.ts"]),
    );

    graph.edges = vec![
        edge(
            &ts,
            "app",
            "src/app/main.ts",
            "api",
            Some("src/api/index.ts"),
            1,
        ),
        edge(
            &ts,
            "app",
            "src/app/main.ts",
            "legacy",
            Some("src/legacy/old.ts"),
            2,
        ),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    assert!(findings_for(evaluate(&graph, &policies), "no_internal_imports").is_empty());

    graph.edges.push(edge(
        &ts,
        "app",
        "src/app/main.ts",
        "api",
        Some("src/api/http.ts"),
        3,
    ));
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(
        findings[0].file.as_deref(),
        Some(Path::new("src/app/main.ts"))
    );
    assert_eq!(findings[0].line, Some(3));
}

#[test]
fn no_internal_imports_flags_internal_and_impl_path_segments() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "com.example", "com/example", None, &["A.java"]),
    );
    insert_package(
        &mut graph,
        package(
            &java,
            "com.example.internal",
            "com/example/internal",
            Some(PackageId::new(&java, "com.example")),
            &["Secret.java"],
        ),
    );
    attach_children(&mut graph);
    graph.edges = vec![edge(
        &java,
        "com.example",
        "A.java",
        "com.example.internal",
        Some("Secret.java"),
        7,
    )];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].package.as_deref(), Some("com.example"));
}

#[test]
fn no_internal_imports_allows_same_package_and_skips_unresolved() {
    let ts = LanguageId::typescript();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(
            &ts,
            "api",
            "src/api",
            None,
            &["src/api/index.ts", "src/api/http.ts"],
        ),
    );
    graph.edges = vec![edge(
        &ts,
        "api",
        "src/api/index.ts",
        "api",
        Some("src/api/http.ts"),
        1,
    )];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    assert!(findings_for(evaluate(&graph, &policies), "no_internal_imports").is_empty());
}

#[test]
fn python_public_entry_is_init_py() {
    let py = LanguageId::python();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&py, "app", "app", None, &["app/main.py"]),
    );
    insert_package(
        &mut graph,
        package(
            &py,
            "pkg",
            "pkg",
            None,
            &["pkg/__init__.py", "pkg/internal_impl.py"],
        ),
    );
    graph.edges = vec![edge(
        &py,
        "app",
        "app/main.py",
        "pkg",
        Some("pkg/internal_impl.py"),
        2,
    )];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
}

#[test]
fn rust_public_entries_are_lib_mod_and_main() {
    let rust = LanguageId::rust();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&rust, "app", "app", None, &["app/src/main.rs"]),
    );
    insert_package(
        &mut graph,
        package(
            &rust,
            "core",
            "core",
            None,
            &["core/src/lib.rs", "core/src/hidden.rs"],
        ),
    );
    graph.edges = vec![
        edge(
            &rust,
            "app",
            "app/src/main.rs",
            "core",
            Some("core/src/lib.rs"),
            1,
        ),
        edge(
            &rust,
            "app",
            "app/src/main.rs",
            "core",
            Some("core/src/hidden.rs"),
            2,
        ),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, Some(2));
}

#[test]
fn java_public_entries_are_types_in_the_package_root() {
    let java = LanguageId::java();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&java, "app", "app", None, &["app/Main.java"]),
    );
    insert_package(
        &mut graph,
        package(
            &java,
            "api",
            "api",
            None,
            &["api/Port.java", "api/nested/Helper.java"],
        ),
    );
    graph.edges = vec![
        edge(
            &java,
            "app",
            "app/Main.java",
            "api",
            Some("api/Port.java"),
            1,
        ),
        edge(
            &java,
            "app",
            "app/Main.java",
            "api",
            Some("api/nested/Helper.java"),
            2,
        ),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, Some(2));
}

#[test]
fn csharp_public_entries_are_types_in_the_package_root() {
    let csharp = LanguageId::csharp();
    let mut graph = ArchGraph::default();
    insert_package(
        &mut graph,
        package(&csharp, "App", "App", None, &["App/Main.cs"]),
    );
    insert_package(
        &mut graph,
        package(
            &csharp,
            "Api",
            "Api",
            None,
            &["Api/Port.cs", "Api/nested/Helper.cs"],
        ),
    );
    graph.edges = vec![
        edge(&csharp, "App", "App/Main.cs", "Api", Some("Api/Port.cs"), 1),
        edge(
            &csharp,
            "App",
            "App/Main.cs",
            "Api",
            Some("Api/nested/Helper.cs"),
            2,
        ),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, Some(2));
}

#[test]
fn c_public_entries_are_headers_in_include_or_package_root() {
    let c = LanguageId::c();
    let mut graph = ArchGraph::default();
    insert_package(&mut graph, package(&c, "app", "app", None, &["app/main.c"]));
    insert_package(
        &mut graph,
        package(
            &c,
            "lib",
            "lib",
            None,
            &["lib/api.h", "lib/include/util.h", "lib/src/secret.h"],
        ),
    );
    graph.edges = vec![
        edge(&c, "app", "app/main.c", "lib", Some("lib/api.h"), 1),
        edge(
            &c,
            "app",
            "app/main.c",
            "lib",
            Some("lib/include/util.h"),
            2,
        ),
        edge(&c, "app", "app/main.c", "lib", Some("lib/src/secret.h"), 3),
    ];
    let policies = policies_from_values(&[("no_internal_imports", RuleValue::Bool(true))]);
    let findings = findings_for(evaluate(&graph, &policies), "no_internal_imports");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].line, Some(3));
}

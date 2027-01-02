//! Cross-language declarations are joined after each JVM frontend has resolved
//! its own types. The other frontend determines which declarations carry data.
use super::index::{index, relation, token, Document};
use super::Project;
use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::{json, Value};
use tempfile::TempDir;

const APP: &str = "src/app/App.java";
const API: &str = "src/one/Services.kt";
const PORT: &str = "scip-java maven main 1 api/Port#";
const PLAN: &str = "scip-java maven main 1 api/Plan#";
const RECORD: &str = "scip-java maven main 1 records/Request#";
const USE: &str = "src/orders/Use.kt";

fn project() -> Project {
    let p = Project(TempDir::new().unwrap(), TempDir::new().unwrap());
    p.write("archmonitor.yaml",b"version: 1\nroots: [src]\nrules:\n  max_injected_dependencies: 1\n  min_interface_implementations: 1\n");
    p.write(
        API,
        b"package api\ninterface Port\ndata class Plan(val id: Int)\n",
    );
    p.write(
        "src/two/Port.kt",
        b"package api\ninterface Port\nclass Plan\n",
    );
    p.write(APP, b"package app;\nimport api.Port;\nimport api.Plan;\nclass App implements Port {\n  App(List<Plan> a, Port s, Plan b, Map<Plan, Port> c) {}\n}\n");
    p.write(
        "src/records/Request.java",
        b"package records;\npublic record Request(int id) {}\n",
    );
    p.write(
        USE,
        b"package orders\nimport records.Request as Payload\nclass Use(a: Payload, b: Worker)\n",
    );
    p
}

fn graph(p: &Project, documents: &[Document]) -> Value {
    let mut command = cargo_bin_cmd!("archmonitor");
    command
        .env("XDG_CACHE_HOME", p.1.path())
        .current_dir(p.0.path())
        .arg("graph");
    if !documents.is_empty() {
        p.write("joint.scip", &index("file:///project", documents));
        command.args(["--scip", "joint.scip"]);
    }
    let result = command.assert().success();
    serde_json::from_slice(&result.get_output().stdout).unwrap()
}

fn labels(graph: &Value, file: &str) -> Value {
    graph["injections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["file"] == file)
        .unwrap()["collaborators"]
        .clone()
}

fn port_file(graph: &Value) -> Value {
    graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|edge| edge["raw_target"] == "api.Port")
        .unwrap()["to_file"]
        .clone()
}

fn api() -> Document {
    Document::new(
        API,
        &[token(1, 10, 14, PORT, true), token(2, 11, 15, PLAN, true)],
    )
}

#[test]
fn a_joint_index_selects_the_peer_file_parent_and_wrapped_data() {
    let p = project();
    let source = graph(&p, &[]);
    assert_eq!(port_file(&source), "src/two/Port.kt");
    assert_eq!(source["implementations"].as_array().unwrap().len(), 2);
    assert_eq!(
        labels(&source, APP),
        json!(["List<Plan>", "Port", "Plan", "Map<Plan, Port>"])
    );
    let app = Document::new(
        APP,
        &[
            token(1, 11, 15, PORT, false),
            token(2, 11, 15, PLAN, false),
            token(3, 21, 25, PORT, false),
            token(4, 11, 15, PLAN, false),
            token(4, 20, 24, PORT, false),
            token(4, 28, 32, PLAN, false),
            token(4, 40, 44, PLAN, false),
            token(4, 46, 50, PORT, false),
        ],
    );
    let result = graph(&p, &[api(), app]);
    assert_eq!(port_file(&result), API);
    assert_eq!(result["implementations"].as_array().unwrap().len(), 1);
    assert_eq!(
        result["implementations"][0]["contract"],
        format!("kotlin:{API}:api.Port:2")
    );
    assert_eq!(labels(&result, APP), json!(["Port", "Map<Plan, Port>"]));
}

#[test]
fn wrong_peer_name_preserves_the_source_route_and_all_parents() {
    let p = project();
    let app = Document::new(
        APP,
        &[token(1, 11, 15, PLAN, false), token(3, 21, 25, PLAN, false)],
    );
    let result = graph(&p, &[api(), app]);
    assert_eq!(port_file(&result), "src/two/Port.kt");
    assert_eq!(result["implementations"].as_array().unwrap().len(), 2);
}

#[test]
fn a_java_record_in_a_kotlin_constructor_needs_its_declaration() {
    let p = project();
    p.write("src/records/All.kt", b"package records\nclass Another\n");
    let usage = Document::new(
        USE,
        &[
            token(1, 15, 22, RECORD, false),
            token(2, 13, 20, RECORD, false),
        ],
    );
    let request = Document::new(
        "src/records/Request.java",
        &[token(1, 14, 21, RECORD, true)],
    );
    assert_eq!(labels(&graph(&p, &[]), USE), json!(["Payload", "Worker"]));
    let result = graph(&p, &[request, usage]);
    assert_eq!(labels(&result, USE), json!(["Worker"]));
    let import = result["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["from_file"] == USE)
        .unwrap();
    assert_eq!(import["to_file"], "src/records/Request.java");
}

#[test]
fn type_relationships_select_a_peer_without_counting_a_method_override() {
    let p = project();
    let name = "scip-java maven main 1 app/App#";
    let mut app = Document::new(APP, &[token(3, 6, 9, name, true)]);
    app.relations.push(relation(name, PORT));
    app.relations.push(relation(&format!("{name}run()."), PORT));
    let result = graph(&p, &[api(), app]);
    assert_eq!(result["implementations"].as_array().unwrap().len(), 1);
    assert_eq!(
        result["implementations"][0]["contract"],
        format!("kotlin:{API}:api.Port:2")
    );
}

#[test]
fn a_peer_from_the_second_star_import_can_be_the_verified_parent() {
    let p = project();
    p.write(
        "src/other/Port.java",
        b"package other; public interface Port {}",
    );
    p.write(
        APP,
        b"package app;\nimport other.*;\nimport api.*;\nclass App implements Port {}\n",
    );
    let app = Document::new(APP, &[token(3, 21, 25, PORT, false)]);
    let result = graph(&p, &[api(), app]);
    assert_eq!(
        result["implementations"][0]["contract"],
        format!("kotlin:{API}:api.Port:2")
    );
    p.write(
        APP,
        b"package app;\nimport other.Port;\nimport api.*;\nclass App implements Port {}\n",
    );
    let app = Document::new(APP, &[token(3, 21, 25, PORT, false)]);
    let result = graph(&p, &[api(), app]);
    assert_eq!(
        result["implementations"][0]["contract"],
        "java:src/other/Port.java:other.Port:1"
    );
}

#[test]
fn a_peer_owner_is_required_by_import_checks_even_with_contract_checks_off() {
    let p = project();
    p.write(
        "archmonitor.yaml",
        b"version: 1\nroots: [src]\nrules: {no_package_cycles: true}\n",
    );
    p.write(APP, b"package app;\nimport api.Port;\nclass App {}\n");
    let app = "scip-java maven main 1 app/App#";
    let other = "scip-java maven main 1 other/Port#";
    for (link, success) in [(None, false), (Some(PLAN), false), (Some(PORT), true)] {
        let mut imports = vec![token(2, 6, 9, app, true)];
        if let Some(name) = link {
            imports.push(token(1, 11, 15, name, false));
        }
        let docs = [
            api(),
            Document::new(APP, &imports),
            Document::new("src/two/Port.kt", &[token(1, 10, 14, other, true)]),
            Document::new(
                "src/records/Request.java",
                &[token(1, 14, 21, RECORD, true)],
            ),
            Document::new(USE, &[token(1, 15, 22, RECORD, false)]),
        ];
        p.write("index.scip", &index("file:///project", &docs));
        let checked = p.check(&["--require-scip-links", "--fail-on", "never", "--verbose"]);
        if success {
            checked
                .success()
                .stdout(predicates::str::contains("java imports"));
        } else {
            checked
                .code(2)
                .stderr(predicates::str::contains("java imports"));
        }
    }
}

#[test]
fn only_the_indexed_copy_can_close_a_type_cycle() {
    let p = Project(TempDir::new().unwrap(), TempDir::new().unwrap());
    p.write(
        "archmonitor.yaml",
        b"severity: error\nrules: {no_type_cycles: true}\n",
    );
    p.write(APP, b"package api;\nclass App { Port p; }\n");
    p.write(API, b"package api\nclass Port(val owner: App)\n");
    let other = "src/two/Port.kt";
    p.write(other, b"package api\nclass Port\n");
    for (path, code) in [(other, 0), (API, 1)] {
        let documents = [
            Document::new(APP, &[token(1, 12, 16, PORT, false)]),
            Document::new(path, &[token(1, 6, 10, PORT, true)]),
        ];
        p.write("joint.scip", &index("file:///project", &documents));
        cargo_bin_cmd!("archmonitor")
            .env("XDG_CACHE_HOME", p.1.path())
            .current_dir(p.0.path())
            .args(["check", "--format", "json", "--scip", "joint.scip"])
            .assert()
            .code(code);
    }
}

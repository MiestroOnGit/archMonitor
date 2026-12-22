mod common;

use archmonitor_plugin_api::slash_path;
use common::{extract, source};

#[test]
fn resolves_project_imports_and_records_unresolved() {
    let facts = extract(vec![
        source(
            "src/com/example/api/Greeter.java",
            "package com.example.api;\npublic interface Greeter { String greet(); }\n",
        ),
        source(
            "src/com/example/app/App.java",
            r#"
package com.example.app;

import com.example.api.Greeter;
import com.example.api.MissingType;
import java.util.List;
import org.slf4j.Logger;

public class App {
    private final Greeter greeter;
    public App(Greeter greeter) { this.greeter = greeter; }
}
"#,
        ),
    ]);

    let edge = facts
        .edges
        .iter()
        .find(|edge| edge.raw_target == "com.example.api.Greeter")
        .expect("resolved project import");
    assert_eq!(edge.to_package.as_str(), "java:com.example.api");
    assert_eq!(
        edge.to_file.as_ref().map(|path| slash_path(path)),
        Some("src/com/example/api/Greeter.java".to_string())
    );
    assert_eq!(edge.from_package.as_str(), "java:com.example.app");

    assert!(
        facts
            .edges
            .iter()
            .all(|edge| edge.raw_target != "com.example.api.MissingType"),
        "unresolved imports must not become edges"
    );
    let missing = facts
        .unresolved
        .iter()
        .find(|item| item.target == "com.example.api.MissingType")
        .expect("project-looking unresolved import");
    assert!(!missing.external);

    let jdk = facts
        .unresolved
        .iter()
        .find(|item| item.target == "java.util.List")
        .expect("jdk import recorded as unresolved");
    assert!(jdk.external);
    assert!(facts
        .edges
        .iter()
        .all(|edge| !edge.raw_target.starts_with("java.")));

    let logger = facts
        .unresolved
        .iter()
        .find(|item| item.target == "org.slf4j.Logger")
        .expect("external library import");
    assert!(logger.external);
}

#[test]
fn fully_qualified_names_become_edges() {
    let facts = extract(vec![
        source(
            "src/app/store/Store.java",
            "package app.store;\npublic class Store { public static class Row {} public static void open() {} }\n",
        ),
        source(
            "src/app/domain/Order.java",
            r#"package app.domain;

class Order {
    app.store.Store store;
    java.util.List<app.store.Store.Row> rows;
    void save() { app.store.Store.open(); this.store.toString(); }
    app.domain.Order self;
}
"#,
        ),
    ]);

    let found: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| {
            (
                edge.line,
                edge.to_package.as_str(),
                edge.raw_target.as_str(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (4, "java:app.store", "app.store.Store"),
            (5, "java:app.store", "app.store.Store.Row"),
            (6, "java:app.store", "app.store.Store"),
        ]
    );
    assert!(facts.unresolved.is_empty(), "{:?}", facts.unresolved);
}

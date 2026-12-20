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

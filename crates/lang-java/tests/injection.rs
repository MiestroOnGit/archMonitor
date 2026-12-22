mod common;

use archmonitor_plugin_api::InjectionSite;
use common::{extract, source};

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
fn counts_constructor_and_field_injection() {
    let facts = extract(vec![source(
        "src/com/example/app/Service.java",
        r#"
package com.example.app;

import javax.inject.Inject;
import org.springframework.beans.factory.annotation.Autowired;

public class Service {
    @Inject
    private Repo repo;

    @Autowired
    private Clock clock;

    private int ignored;

    public Service(Repo repo, Clock clock, int retries, String name) {}
}
"#,
    )]);

    let service = type_named(&facts, "Service");
    let constructor = facts
        .injections
        .iter()
        .find(|item| item.type_id == service.id && item.site == InjectionSite::Constructor)
        .expect("constructor injection");
    // Primitive and String parameters are excluded from the collaborator budget.
    assert_eq!(constructor.collaborator_count, 2);
    assert_eq!(constructor.collaborators, vec!["Repo", "Clock"]);

    let fields: Vec<_> = facts
        .injections
        .iter()
        .filter(|item| item.type_id == service.id && item.site == InjectionSite::Field)
        .collect();
    assert_eq!(fields.len(), 2);
    assert!(fields.iter().all(|item| item.collaborator_count == 1));
    assert!(fields.iter().any(|item| item.collaborators == ["Repo"]));
    assert!(fields.iter().any(|item| item.collaborators == ["Clock"]));
}

#[test]
fn data_types_of_other_files_are_no_collaborators() {
    let service =
        "package a;\nimport z.Order;\nclass Service { Service(Repo repo, Order order) {} }\n";
    let facts = extract(vec![
        source("src/a/Service.java", service),
        source(
            "src/z/Order.java",
            "package z;\npublic record Order(int id) {}\n",
        ),
    ]);
    assert_eq!(facts.injections[0].collaborators, ["Repo"]);
    assert_eq!(facts.injections[0].collaborator_count, 1);
}

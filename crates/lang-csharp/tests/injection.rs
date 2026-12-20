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
fn counts_constructor_primary_and_inject_sites() {
    let facts = extract(vec![source(
        "src/Com/Example/App/Service.cs",
        r#"
namespace Com.Example.App;

public class Service
{
    [Inject]
    private Repo repo;

    [Inject]
    public Clock Clock { get; set; }

    private int ignored;

    public Service(Repo repo, Clock clock, int retries, string name) {}
}

public class Primary(Repo repo, int retries) {}
"#,
    )]);

    let service = type_named(&facts, "Service");
    let constructor = facts
        .injections
        .iter()
        .find(|item| item.type_id == service.id && item.site == InjectionSite::Constructor)
        .expect("constructor injection");
    assert_eq!(constructor.collaborator_count, 2);
    assert_eq!(constructor.collaborators, vec!["Repo", "Clock"]);

    let fields: Vec<_> = facts
        .injections
        .iter()
        .filter(|item| item.type_id == service.id && item.site == InjectionSite::Field)
        .collect();
    assert_eq!(fields.len(), 2);
    assert!(fields.iter().any(|item| item.collaborators == ["Repo"]));
    assert!(fields.iter().any(|item| item.collaborators == ["Clock"]));

    let primary = type_named(&facts, "Primary");
    let primary_ctor = facts
        .injections
        .iter()
        .find(|item| item.type_id == primary.id && item.site == InjectionSite::Constructor)
        .expect("primary constructor");
    assert_eq!(primary_ctor.collaborator_count, 1);
    assert_eq!(primary_ctor.collaborators, vec!["Repo"]);
}

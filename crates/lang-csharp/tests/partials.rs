mod common;

use archmonitor_plugin_api::InjectionSite;
use common::{extract, source};

#[test]
fn merges_partial_types_onto_canonical_declaration() {
    let facts = extract(vec![
        source(
            "src/Com/Example/App/Service.A.cs",
            r#"
namespace Com.Example.App;
public interface Repo {}
public partial class Service : Repo
{
    public Service(Repo repo) {}
}
"#,
        ),
        source(
            "src/Com/Example/App/Service.B.cs",
            r#"
namespace Com.Example.App;
public partial class Service
{
    public class Nested {}
}
"#,
        ),
    ]);

    let services: Vec<_> = facts
        .types
        .iter()
        .filter(|ty| ty.name == "Service")
        .collect();
    assert_eq!(services.len(), 1, "partial declarations must merge");
    let service = services[0];
    assert_eq!(
        service.file.to_string_lossy(),
        "src/Com/Example/App/Service.A.cs"
    );

    let repo = facts
        .types
        .iter()
        .find(|ty| ty.name == "Repo")
        .expect("Repo");
    assert!(facts
        .implementations
        .iter()
        .any(|item| item.implementor == service.id && item.contract == repo.id));

    let nested = facts
        .types
        .iter()
        .find(|ty| ty.name == "Nested")
        .expect("Nested");
    assert_eq!(nested.parent_type.as_ref(), Some(&service.id));

    let ctor = facts
        .injections
        .iter()
        .find(|item| item.site == InjectionSite::Constructor && item.collaborators == ["Repo"])
        .expect("constructor from first partial");
    assert_eq!(ctor.type_id, service.id);
}

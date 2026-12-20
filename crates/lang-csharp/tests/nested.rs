mod common;

use archmonitor_plugin_api::{slash_path, TypeKind};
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
fn extracts_nested_and_local_types() {
    let facts = extract(vec![source(
        "src/Com/Example/App/Outer.cs",
        r#"
namespace Com.Example.App;

public class Outer
{
    public class NestedMember {}
    public interface NestedApi {}
    public enum NestedKind { A }

    public void Run()
    {
        // local types are rare in C#; nested types inside methods still count
    }

    public class Inner
    {
        public class Deep {}
    }
}
"#,
    )]);

    let outer = type_named(&facts, "Outer");
    let nested_member = type_named(&facts, "NestedMember");
    let nested_api = type_named(&facts, "NestedApi");
    let nested_kind = type_named(&facts, "NestedKind");
    let inner = type_named(&facts, "Inner");
    let deep = type_named(&facts, "Deep");

    assert_eq!(nested_member.parent_type.as_ref(), Some(&outer.id));
    assert!(nested_member.is_nested);
    assert!(nested_member.is_static_nested);
    assert!(!nested_member.nested_in_function);

    assert_eq!(nested_api.kind, TypeKind::Interface);
    assert!(nested_api.is_nested);
    assert!(nested_api.is_static_nested);

    assert_eq!(nested_kind.kind, TypeKind::Enum);
    assert!(nested_kind.is_nested);

    assert_eq!(inner.parent_type.as_ref(), Some(&outer.id));
    assert_eq!(deep.parent_type.as_ref(), Some(&inner.id));
    assert_eq!(deep.qualified_name, "Com.Example.App.Outer.Inner.Deep");
}

#[test]
fn recovers_facts_from_broken_file_without_inventing() {
    let facts = extract(vec![source(
        "src/Com/Broken/Broken.cs",
        r#"
namespace Com.Broken;

public class Recovered
{
    public Recovered() {}
}

public class Broken
{
    public void Oops( {
}
"#,
    )]);

    assert!(
        !facts.diagnostics.is_empty(),
        "broken files must attach parse diagnostics"
    );
    assert!(facts
        .diagnostics
        .iter()
        .any(|diag| slash_path(&diag.file) == "src/Com/Broken/Broken.cs"));

    let recovered = facts
        .types
        .iter()
        .find(|ty| ty.name == "Recovered")
        .expect("recovered type from partial parse");
    assert_eq!(recovered.qualified_name, "Com.Broken.Recovered");
    assert!(facts.packages.iter().any(|pkg| pkg.name == "Com.Broken"));

    assert!(
        facts.types.iter().all(|ty| !ty.name.is_empty()),
        "partial parses must not invent unnamed types"
    );
}

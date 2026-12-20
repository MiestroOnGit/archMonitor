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
fn extracts_nested_local_and_anonymous_types() {
    let facts = extract(vec![source(
        "src/com/example/app/Outer.java",
        r#"
package com.example.app;

public class Outer {
    public static class StaticMember {}
    public class Inner {}
    public interface NestedApi {}
    public enum NestedKind { A }

    public void run() {
        class LocalHelper {}
        Runnable task = new Runnable() {
            public void run() {}
        };
    }
}
"#,
    )]);

    let outer = type_named(&facts, "Outer");
    let static_member = type_named(&facts, "StaticMember");
    let inner = type_named(&facts, "Inner");
    let nested_api = type_named(&facts, "NestedApi");
    let nested_kind = type_named(&facts, "NestedKind");
    let local = type_named(&facts, "LocalHelper");
    let anonymous = facts
        .types
        .iter()
        .find(|ty| ty.name.starts_with("$anon"))
        .expect("anonymous type");

    assert_eq!(static_member.parent_type.as_ref(), Some(&outer.id));
    assert!(static_member.is_nested);
    assert!(static_member.is_static_nested);
    assert!(!static_member.nested_in_function);

    assert_eq!(inner.parent_type.as_ref(), Some(&outer.id));
    assert!(inner.is_nested);
    assert!(!inner.is_static_nested);

    assert_eq!(nested_api.kind, TypeKind::Interface);
    assert!(nested_api.is_nested);
    assert!(nested_api.is_static_nested);

    assert_eq!(nested_kind.kind, TypeKind::Enum);
    assert!(nested_kind.is_nested);
    assert!(nested_kind.is_static_nested);

    assert_eq!(local.parent_type.as_ref(), Some(&outer.id));
    assert!(local.is_nested);
    assert!(local.nested_in_function);
    assert!(!local.is_static_nested);

    assert_eq!(anonymous.parent_type.as_ref(), Some(&outer.id));
    assert!(anonymous.is_nested);
    assert!(anonymous.nested_in_function);
    assert!(!anonymous.is_static_nested);
    assert!(anonymous.is_concrete);
}

#[test]
fn recovers_facts_from_broken_file_without_inventing() {
    let facts = extract(vec![source(
        "src/com/broken/Broken.java",
        r#"
package com.broken;

public class Recovered {
    public Recovered() {}
}

public class Broken {
    public void oops( {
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
        .any(|diag| slash_path(&diag.file) == "src/com/broken/Broken.java"));

    let recovered = facts
        .types
        .iter()
        .find(|ty| ty.name == "Recovered")
        .expect("recovered type from partial parse");
    assert_eq!(recovered.qualified_name, "com.broken.Recovered");
    assert!(facts.packages.iter().any(|pkg| pkg.name == "com.broken"));

    assert!(
        facts.types.iter().all(|ty| !ty.name.is_empty()),
        "partial parses must not invent unnamed types"
    );
}

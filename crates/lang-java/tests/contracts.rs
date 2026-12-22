mod common;

use archmonitor_plugin_api::{InjectionSite, TypeKind};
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
fn records_implementations_when_contract_resolves() {
    let facts = extract(vec![
        source(
            "src/com/example/api/Greeter.java",
            "package com.example.api;\npublic interface Greeter {}\n",
        ),
        source(
            "src/com/example/api/AbstractGreeter.java",
            "package com.example.api;\npublic abstract class AbstractGreeter implements Greeter {}\n",
        ),
        source(
            "src/com/example/app/HelloGreeter.java",
            r#"
package com.example.app;
import com.example.api.AbstractGreeter;
import com.example.api.Greeter;
import java.io.Serializable;
public class HelloGreeter extends AbstractGreeter implements Greeter, Serializable {}
"#,
        ),
        source(
            "src/com/example/api/ChildGreeter.java",
            "package com.example.api;\npublic interface ChildGreeter extends Greeter {}\n",
        ),
    ]);

    let hello = type_named(&facts, "HelloGreeter");
    let greeter = type_named(&facts, "Greeter");
    let abstract_greeter = type_named(&facts, "AbstractGreeter");
    let child = type_named(&facts, "ChildGreeter");

    assert!(abstract_greeter.is_contract);
    assert!(!abstract_greeter.is_concrete);
    assert!(hello.is_concrete);

    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == hello.id && item.contract == greeter.id }));
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == hello.id && item.contract == abstract_greeter.id }));
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == abstract_greeter.id && item.contract == greeter.id }));
    assert!(facts
        .implementations
        .iter()
        .any(|item| { item.implementor == child.id && item.contract == greeter.id }));
    assert!(
        facts
            .implementations
            .iter()
            .all(|item| item.contract != hello.id || item.implementor != hello.id),
        "external Serializable must not invent a project contract type"
    );
    assert!(facts
        .types
        .iter()
        .all(|ty| ty.qualified_name != "java.io.Serializable"));
}

#[test]
fn extracts_records_and_enums() {
    let facts = extract(vec![
        source(
            "src/com/example/model/Point.java",
            "package com.example.model;\npublic record Point(int x, Repo repo) {}\n",
        ),
        source(
            "src/com/example/model/Repo.java",
            "package com.example.model;\npublic interface Repo {}\n",
        ),
        source(
            "src/com/example/model/Status.java",
            "package com.example.model;\npublic enum Status implements Named { OK; }\ninterface Named {}\n",
        ),
    ]);

    let point = type_named(&facts, "Point");
    assert_eq!(point.kind, TypeKind::Class);
    assert!(point.is_concrete);
    let ctor = facts
        .injections
        .iter()
        .find(|item| item.type_id == point.id && item.site == InjectionSite::Constructor)
        .expect("record constructor");
    assert_eq!(ctor.collaborator_count, 1);
    assert_eq!(ctor.collaborators, vec!["Repo"]);

    let status = type_named(&facts, "Status");
    assert_eq!(status.kind, TypeKind::Enum);
    let named = type_named(&facts, "Named");
    assert!(facts
        .implementations
        .iter()
        .any(|item| item.implementor == status.id && item.contract == named.id));
}

/// Both files declare the same types outside any package, as exercises do.
#[test]
fn unresolved_nested_names_do_not_recurse_forever() {
    let main = "public class Main {\n  static class Graph { interface Visitor {} }\n  static class Printer implements Main.Graph.Visitor {}\n}\n";
    let facts = extract(vec![
        source("src/ex1/Main.java", main),
        source("src/ex2/Main.java", main),
        source("src/Outer.java", "public class Outer extends lib.Base {}\n"),
        source(
            "src/Job.java",
            "public class Job implements Outer.Mid.Task {}\n",
        ),
    ]);
    assert!(facts.types.iter().any(|ty| ty.name == "Job"));
}

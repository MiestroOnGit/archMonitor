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
            "src/Com/Example/Api/Greeter.cs",
            "namespace Com.Example.Api;\npublic interface Greeter {}\n",
        ),
        source(
            "src/Com/Example/Api/AbstractGreeter.cs",
            "namespace Com.Example.Api;\npublic abstract class AbstractGreeter : Greeter {}\n",
        ),
        source(
            "src/Com/Example/App/HelloGreeter.cs",
            r#"
using Com.Example.Api;
namespace Com.Example.App;
public class HelloGreeter : AbstractGreeter, Greeter {}
"#,
        ),
        source(
            "src/Com/Example/Api/ChildGreeter.cs",
            "namespace Com.Example.Api;\npublic interface ChildGreeter : Greeter {}\n",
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
}

#[test]
fn extracts_records_structs_and_enums() {
    let facts = extract(vec![
        source(
            "src/Com/Example/Model/Point.cs",
            "namespace Com.Example.Model;\npublic record Point(int X, Repo Repo);\n",
        ),
        source(
            "src/Com/Example/Model/Repo.cs",
            "namespace Com.Example.Model;\npublic interface Repo {}\n",
        ),
        source(
            "src/Com/Example/Model/Pair.cs",
            "namespace Com.Example.Model;\npublic record struct Pair(int X, int Y);\n",
        ),
        source(
            "src/Com/Example/Model/Status.cs",
            "namespace Com.Example.Model;\npublic enum Status { Ok }\n",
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

    let pair = type_named(&facts, "Pair");
    assert_eq!(pair.kind, TypeKind::Struct);

    let status = type_named(&facts, "Status");
    assert_eq!(status.kind, TypeKind::Enum);
}

/// Both files declare the same types outside any package, as exercises do.
#[test]
fn unresolved_nested_names_do_not_recurse_forever() {
    let main = "public class Main {\n  public class Graph { public interface IVisitor {} }\n  class Printer : Main.Graph.IVisitor {}\n}\n";
    let facts = extract(vec![
        source("src/ex1/Main.cs", main),
        source("src/ex2/Main.cs", main),
        source("src/Outer.cs", "public class Outer : Lib.Base {}\n"),
        source("src/Job.cs", "public class Job : Outer.Mid.ITask {}\n"),
    ]);
    assert!(facts.types.iter().any(|ty| ty.name == "Job"));
}

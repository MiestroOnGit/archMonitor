mod common;

use archmonitor_plugin_api::slash_path;
use common::{extract, source};

#[test]
fn resolves_project_usings_and_records_unresolved() {
    let facts = extract(vec![
        source(
            "src/Com/Example/Api/Greeter.cs",
            "namespace Com.Example.Api;\npublic interface Greeter { string Greet(); }\n",
        ),
        source(
            "src/Com/Example/App/App.cs",
            r#"
using Com.Example.Api;
using Com.Example.Api.MissingType;
using System.Collections.Generic;
using Newtonsoft.Json;

namespace Com.Example.App;

public class App
{
    private readonly Greeter greeter;
    public App(Greeter greeter) { this.greeter = greeter; }
}
"#,
        ),
    ]);

    let edge = facts
        .edges
        .iter()
        .find(|edge| edge.raw_target == "Com.Example.Api")
        .expect("resolved project using");
    assert_eq!(edge.to_package.as_str(), "csharp:Com.Example.Api");
    assert_eq!(edge.from_package.as_str(), "csharp:Com.Example.App");

    let typed = facts
        .edges
        .iter()
        .find(|edge| edge.raw_target == "Com.Example.Api.Greeter");
    if let Some(edge) = typed {
        assert_eq!(
            edge.to_file.as_ref().map(|path| slash_path(path)),
            Some("src/Com/Example/Api/Greeter.cs".to_string())
        );
    }

    assert!(
        facts
            .edges
            .iter()
            .all(|edge| edge.raw_target != "Com.Example.Api.MissingType"),
        "unresolved usings must not become edges"
    );
    let missing = facts
        .unresolved
        .iter()
        .find(|item| item.target == "Com.Example.Api.MissingType")
        .expect("project-looking unresolved using");
    assert!(!missing.external);

    let bcl = facts
        .unresolved
        .iter()
        .find(|item| item.target == "System.Collections.Generic")
        .expect("bcl using recorded as unresolved");
    assert!(bcl.external);
    assert!(facts
        .edges
        .iter()
        .all(|edge| !edge.raw_target.starts_with("System.")));

    let json = facts
        .unresolved
        .iter()
        .find(|item| item.target == "Newtonsoft.Json")
        .expect("external library using");
    assert!(json.external);
}

#[test]
fn resolves_global_using_from_declaring_file() {
    let facts = extract(vec![
        source(
            "src/Com/Example/Api/Greeter.cs",
            "namespace Com.Example.Api;\npublic interface Greeter {}\n",
        ),
        source("src/GlobalUsings.cs", "global using Com.Example.Api;\n"),
        source(
            "src/Com/Example/App/Hello.cs",
            r#"
namespace Com.Example.App;
public class HelloGreeter : Greeter {}
"#,
        ),
    ]);

    assert!(facts
        .edges
        .iter()
        .any(|edge| edge.raw_target == "Com.Example.Api"));
    let hello = facts
        .types
        .iter()
        .find(|ty| ty.name == "HelloGreeter")
        .expect("HelloGreeter");
    let greeter = facts
        .types
        .iter()
        .find(|ty| ty.name == "Greeter")
        .expect("Greeter");
    assert!(facts
        .implementations
        .iter()
        .any(|item| item.implementor == hello.id && item.contract == greeter.id));
}

#[test]
fn resolves_alias_and_static_usings() {
    let facts = extract(vec![
        source(
            "src/Com/Example/Api/Greeter.cs",
            "namespace Com.Example.Api;\npublic interface Greeter {}\n",
        ),
        source(
            "src/Com/Example/App/AliasApp.cs",
            r#"
using G = Com.Example.Api.Greeter;
namespace Com.Example.App;
public class AliasApp : G {}
"#,
        ),
        source(
            "src/Com/Example/App/StaticApp.cs",
            r#"
using static Com.Example.Api.Greeter;
namespace Com.Example.App;
public class StaticApp {}
"#,
        ),
    ]);

    assert!(facts
        .edges
        .iter()
        .any(|edge| edge.raw_target == "Com.Example.Api.Greeter"));
    let alias_app = facts
        .types
        .iter()
        .find(|ty| ty.name == "AliasApp")
        .expect("AliasApp");
    let greeter = facts
        .types
        .iter()
        .find(|ty| ty.name == "Greeter")
        .expect("Greeter");
    assert!(facts
        .implementations
        .iter()
        .any(|item| item.implementor == alias_app.id && item.contract == greeter.id));
}

fn qualified_reference_edges(order: &str) -> Vec<(u32, String, String)> {
    let facts = extract(vec![
        source(
            "src/Store.cs",
            "namespace Shop.Store;\npublic class Table { public static void Open() {} }\n",
        ),
        source("src/Order.cs", order),
    ]);
    assert!(facts.unresolved.is_empty(), "{:?}", facts.unresolved);
    facts
        .edges
        .iter()
        .map(|edge| {
            (
                edge.line,
                edge.from_package.as_str().to_string(),
                edge.raw_target.clone(),
            )
        })
        .collect()
}

#[test]
fn qualified_names_become_edges() {
    let edge = |line| {
        (
            line,
            "csharp:Shop.Domain".to_string(),
            "Shop.Store.Table".to_string(),
        )
    };
    let file_scoped = qualified_reference_edges(
        "namespace Shop.Domain;\nclass Order {\n  Shop.Store.Table a;\n  global::Shop.Store.Table b;\n  void Save() {\n    Store.Table.Open();\n  }\n}\n",
    );
    assert_eq!(file_scoped, [edge(3), edge(4), edge(6)]);

    let block_scoped = qualified_reference_edges(
        "namespace Shop {\n  namespace Domain {\n    class Order { Store.Table a; }\n  }\n}\n",
    );
    assert_eq!(block_scoped, [edge(3)]);
}

#[test]
fn global_prefixed_usings_resolve_like_others() {
    let facts = extract(vec![
        source("src/Infra.cs", "namespace App.Infra;\npublic class Repo {}\n"),
        source(
            "src/Domain.cs",
            "using global::App.Infra;\nusing R = global::Org.Lib.Repo;\nusing static global::Org.Lib.St;\nnamespace App.Domain;\nclass A {}\n",
        ),
    ]);
    let edges: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| edge.to_package.as_str())
        .collect();
    assert_eq!(edges, ["csharp:App.Infra"]);
    let libraries: Vec<_> = facts
        .unresolved
        .iter()
        .map(|item| item.target.as_str())
        .collect();
    assert_eq!(libraries, ["Org.Lib.Repo", "Org.Lib.St"]);
}

#[test]
fn a_using_inside_a_directive_is_a_dependency() {
    let facts = extract(vec![
        source("src/Item.cs", "namespace Shop.Stock;\nclass Item {}\n"),
        source(
            "src/Order.cs",
            "#if NET\nusing Shop.Stock;\n#endif\nnamespace Shop.Orders;\nclass Order {}\n",
        ),
    ]);
    let targets: Vec<_> = facts.edges.iter().map(|edge| &edge.raw_target).collect();
    assert_eq!(targets, ["Shop.Stock"]);
}

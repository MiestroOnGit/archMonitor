//! Names that C# finds in a namespace around the code, without a `using`.

mod common;

use archmonitor_plugin_api::LanguageFacts;
use common::{extract, source};

/// `Shop.Orders.OrderRepository -> Shop.IRepository` for each implementation.
fn implementations(facts: &LanguageFacts) -> Vec<String> {
    let name = |id: &archmonitor_plugin_api::TypeId| {
        let ty = facts.types.iter().find(|ty| &ty.id == id);
        ty.map_or_else(|| id.as_str().to_string(), |ty| ty.qualified_name.clone())
    };
    let found = facts.implementations.iter();
    found
        .map(|item| format!("{} -> {}", name(&item.implementor), name(&item.contract)))
        .collect()
}

fn edges(facts: &LanguageFacts) -> Vec<(&str, &str, &str)> {
    let edges = facts.edges.iter();
    edges
        .map(|edge| {
            (
                edge.from_package.as_str(),
                edge.to_package.as_str(),
                edge.raw_target.as_str(),
            )
        })
        .collect()
}

#[test]
fn a_base_type_of_an_enclosing_namespace_is_implemented() {
    let facts = extract(vec![
        source(
            "src/Shop/IRepository.cs",
            "namespace Shop;\npublic interface IRepository { void Save(); }\npublic interface IRepository<T> { void Save(T item); }\npublic abstract record Event(string Id);\n",
        ),
        source(
            "src/Shop/Orders/OrderRepository.cs",
            "namespace Shop.Orders;\npublic class OrderRepository : IRepository { public void Save() { } }\npublic class TypedRepository : IRepository<string> { public void Save(string item) { } }\npublic record OrderPlaced(string Id) : Event(Id);\n",
        ),
        source(
            "src/Shop/Orders/Audit/Log.cs",
            "namespace Shop.Orders.Audit {\n  public class Log : IRepository { public void Save() { } }\n}\n",
        ),
    ]);
    let repository = |name: &str| format!("Shop.Orders.{name} -> Shop.IRepository");
    assert_eq!(
        implementations(&facts),
        [
            repository("Audit.Log"),
            repository("OrderRepository"),
            repository("TypedRepository"),
            "Shop.Orders.OrderPlaced -> Shop.Event".to_string(),
        ]
    );
    let generic = facts.implementations.iter().map(|item| &item.contract);
    assert_eq!(generic.filter(|id| id.as_str().contains("`1")).count(), 1);
}

#[test]
fn the_innermost_namespace_with_the_name_wins() {
    let facts = extract(vec![
        source("src/A.cs", "namespace A;\npublic interface IPort { }\n"),
        source("src/B.cs", "namespace A.B;\npublic interface IPort { }\n"),
        source(
            "src/D.cs",
            "namespace A.B.C.D;\npublic class Impl : IPort { }\n",
        ),
        source(
            "src/E.cs",
            "using A;\nnamespace A.B.E;\npublic class Other : IPort { }\n",
        ),
        source(
            "src/F.cs",
            "namespace A.B.F;\nusing A;\npublic class Scoped : IPort { }\n",
        ),
    ]);
    // A `using` counts where it stands: before the namespaces around its own.
    assert_eq!(
        implementations(&facts),
        [
            "A.B.C.D.Impl -> A.B.IPort",
            "A.B.E.Other -> A.B.IPort",
            "A.B.F.Scoped -> A.IPort"
        ]
    );
}

#[test]
fn a_base_type_may_start_with_part_of_its_namespace() {
    let facts = extract(vec![
        source(
            "src/Api.cs",
            "namespace Shop.Api;\npublic interface IPort { }\npublic class Outer { public abstract class Tool { } }\n",
        ),
        source(
            "src/Web.cs",
            "namespace Shop.Web;\npublic class W : Api.IPort { }\npublic class T : Api.Outer.Tool { }\n",
        ),
    ]);
    assert_eq!(
        implementations(&facts),
        [
            "Shop.Web.W -> Shop.Api.IPort",
            "Shop.Web.T -> Shop.Api.Outer.Tool"
        ]
    );
}

#[test]
fn a_using_inside_a_namespace_may_start_at_an_enclosing_one() {
    let api = source(
        "src/Api.cs",
        "namespace Shop.Api;\npublic interface IPort { }\npublic class Outer { public abstract class Tool { } }\n",
    );
    let block = source(
        "src/Web.cs",
        "namespace Shop {\n  namespace Web {\n    using Api;\n    using P = Api.IPort;\n    public class W : Outer.Tool { }\n    public class V : P { }\n  }\n}\n",
    );
    let facts = extract(vec![api.clone(), block]);
    assert_eq!(facts.unresolved, []);
    let web = ("csharp:Shop.Web", "csharp:Shop.Api");
    assert_eq!(
        edges(&facts),
        [(web.0, web.1, "Api"), (web.0, web.1, "Api.IPort")]
    );
    assert_eq!(
        implementations(&facts),
        [
            "Shop.Web.W -> Shop.Api.Outer.Tool",
            "Shop.Web.V -> Shop.Api.IPort"
        ]
    );

    let file_scoped = source(
        "src/Web.cs",
        "namespace Shop.Web;\nusing Api;\npublic class W : IPort { }\n",
    );
    let facts = extract(vec![api, file_scoped]);
    assert_eq!(edges(&facts), [(web.0, web.1, "Api")]);
    assert_eq!(implementations(&facts), ["Shop.Web.W -> Shop.Api.IPort"]);
}

/// At the top of a file, and after `global::`, a `using` names its target in full.
#[test]
fn a_using_that_starts_at_the_top_is_not_looked_up_in_a_namespace() {
    let logging = source(
        "src/Logging.cs",
        "namespace Shop.Serilog;\npublic interface ILogger { }\n",
    );
    for web in [
        "using Serilog;\nnamespace Shop.Web;\npublic class W : ILogger { }\n",
        "namespace Shop.Web;\nusing global::Serilog;\npublic class W : ILogger { }\n",
    ] {
        let facts = extract(vec![logging.clone(), source("src/Web.cs", web)]);
        assert_eq!(edges(&facts), [], "{web}");
        let unresolved: Vec<_> = facts.unresolved.iter().map(|item| &item.target).collect();
        assert_eq!(unresolved, ["Serilog"], "{web}");
        assert!(facts.unresolved[0].external, "{web}");
        assert_eq!(implementations(&facts), [] as [&str; 0], "{web}");
    }
}

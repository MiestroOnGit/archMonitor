//! Dotted names in code: which of them are dependencies.

mod common;

use common::{extract, source};

/// Lines and targets of the dependencies of `code`, in a project with
/// `Shop.Stock` and `Shop.Billing`.
fn edges(code: &str) -> Vec<(u32, String)> {
    let facts = extract(vec![
        source(
            "src/Stock.cs",
            "namespace Shop.Stock;\npublic class Repo<T> { public class Row {} }\npublic class Item { public static Item Default; }\n",
        ),
        source(
            "src/Billing.cs",
            "namespace Shop.Billing;\npublic class Builder { public static Builder Create(object o) => null; }\n",
        ),
        source("src/Code.cs", code),
    ]);
    let edges = facts.edges.iter();
    edges
        .filter(|edge| edge.from_file.ends_with("Code.cs"))
        .map(|edge| (edge.line, edge.raw_target.clone()))
        .collect()
}

#[test]
fn type_arguments_do_not_hide_a_generic_type() {
    let found = edges(
        "namespace App;\nclass A {\n  Shop.Stock.Repo<int> a;\n  Shop.Stock.Repo<int>.Row b;\n  object C() => Shop.Stock.Repo<int>.Default;\n}\n",
    );
    let repo = "Shop.Stock.Repo".to_string();
    assert_eq!(
        found,
        [(3, repo.clone()), (4, format!("{repo}.Row")), (5, repo)]
    );
}

#[test]
fn names_inside_arguments_are_read() {
    let found = edges(
        "namespace App;\nclass A {\n  object F() => Shop.Billing.Builder.Create(\n    Shop.Stock.Item.Default).Build();\n  Shop.Stock.Repo<\n    Shop.Billing.Builder> g;\n}\n",
    );
    let found: Vec<_> = found
        .iter()
        .map(|(line, target)| (*line, target.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (3, "Shop.Billing.Builder"),
            (4, "Shop.Stock.Item"),
            (5, "Shop.Stock.Repo"),
            (6, "Shop.Billing.Builder"),
        ]
    );
}

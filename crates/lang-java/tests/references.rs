//! Dotted names in code: which of them are dependencies.

mod common;

use common::{extract, source};

#[test]
fn names_inside_arguments_are_read() {
    let facts = extract(vec![
        source(
            "app/stock/Item.java",
            "package app.stock;\npublic class Item { public static int D; }\n",
        ),
        source(
            "app/stock/Repo.java",
            "package app.stock;\npublic class Repo<T> { public static class Row {} }\n",
        ),
        source(
            "app/billing/Box.java",
            "package app.billing;\npublic class Box { public static Box B; Box make(int d) { return this; } }\n",
        ),
        source(
            "app/orders/Order.java",
            "package app.orders;\nclass Order {\n  Object f() { return app.billing.Box.B.make(\n    app.stock.Item.D).n; }\n  app.stock.Repo<\n    app.billing.Box>.Row row;\n}\n",
        ),
    ]);
    let edges = facts.edges.iter();
    let found: Vec<_> = edges
        .map(|edge| (edge.line, edge.raw_target.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (3, "app.billing.Box"),
            (4, "app.stock.Item"),
            (5, "app.stock.Repo.Row"),
            (6, "app.billing.Box"),
        ]
    );
}

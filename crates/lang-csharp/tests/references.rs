//! Dotted names in code: which of them are dependencies.

mod common;

use common::{extract, source};

/// Lines and targets of the dependencies of `code`, in a project with
/// `Shop.Stock` and `Shop.Billing`.
fn edges(code: &str) -> Vec<(u32, String)> {
    let facts = extract(vec![
        source(
            "src/Stock.cs",
            "namespace Shop.Stock;\npublic class Repo<T> { public class Row {} }\npublic class Item { public static Item Default; }\npublic class RequiredAttribute {}\n",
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

/// `Customer` is a sibling namespace with a type `Address`, and also a value.
fn targets_beside_a_customer_namespace(files: &[&str]) -> Vec<String> {
    let mut sources = vec![source(
        "src/Address.cs",
        "namespace Shop.Customer;\npublic class Address { public static string Home; }\n",
    )];
    for (index, code) in files.iter().enumerate() {
        sources.push(source(&format!("src/Order{index}.cs"), code));
    }
    let facts = extract(sources);
    facts
        .edges
        .iter()
        .map(|edge| edge.raw_target.clone())
        .collect()
}

#[test]
fn members_and_variables_win_over_namespaces() {
    for body in [
        "Buyer Customer; string F() => Customer.Address;",
        "Buyer Customer { get; set; } string F() { return Customer.Address; }",
        "string F(Buyer Customer) => Customer.Address;",
        "string F() { var Customer = Find(); return Customer.Address; }",
        "string F() { foreach (var Customer in all) { Use(Customer.Address); } }",
        "string F() => all.Select(Customer => Customer.Address);",
        "string F(object o) => o is Buyer Customer ? Customer.Address : null;",
        "string F() { var (Customer, count) = Find(); return Customer.Address; }",
        "string F() { foreach (var (id, (Customer, n)) in all) { Use(Customer.Address); } }",
        "extension(Buyer Customer) { string F() => Customer.Address; }",
    ] {
        let code = format!("namespace Shop.Orders;\nclass Order {{ {body} }}\n");
        let found = targets_beside_a_customer_namespace(&[&code]);
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

#[test]
fn top_level_statements_see_the_variables_of_each_other() {
    let edges = |declares: &str| {
        let code = format!("Use(Customer.Address);\n{declares}\n");
        let facts = extract(vec![
            source(
                "src/Address.cs",
                "namespace Customer;\npublic class Address {}\n",
            ),
            source("src/Program.cs", &code),
        ]);
        facts.edges.len()
    };
    assert_eq!(edges("var Supplier = Find();"), 1);
    assert_eq!(edges("var Customer = Find();"), 0);
}

#[test]
fn inherited_and_partial_members_win_over_namespaces() {
    let uses =
        "namespace Shop.Orders;\npartial class Order : Base { string F() => Customer.Address; }\n";
    for declares in [
        "namespace Shop.Orders;\nclass Base { protected Buyer Customer; }\n",
        "namespace Shop.Orders;\nclass Base : Root {}\nclass Root { protected Buyer Customer; }\n",
        "namespace Shop.Orders;\npartial class Order { Buyer Customer { get; } }\n",
    ] {
        let found = targets_beside_a_customer_namespace(&[uses, declares]);
        assert!(found.is_empty(), "{declares}: {found:?}");
    }
    assert_eq!(
        targets_beside_a_customer_namespace(&[uses]),
        ["Shop.Customer.Address"]
    );
}

#[test]
fn a_type_position_is_never_a_value() {
    let code = "namespace Shop.Orders;\nclass Order { Buyer Customer; Customer.Address home; }\n";
    assert_eq!(
        targets_beside_a_customer_namespace(&[code]),
        ["Shop.Customer.Address"]
    );
}

#[test]
fn attributes_may_leave_out_their_suffix() {
    let found = edges(
        "namespace App;\nclass A {\n  [Shop.Stock.Required] int a;\n  [Shop.Stock.RequiredAttribute] int b;\n}\n",
    );
    let target = "Shop.Stock.RequiredAttribute".to_string();
    assert_eq!(found, [(3, target.clone()), (4, target)]);
}

#[test]
fn the_name_of_a_namespace_is_not_a_dependency() {
    for code in [
        "namespace Shop.Stock.Item.Tests;\nclass A {}\n",
        "namespace Shop.Stock.Item.Tests\n{\n  class A {}\n}\n",
    ] {
        assert_eq!(edges(code), [], "{code}");
    }
}

#[test]
fn code_after_a_syntax_error_keeps_the_file_scoped_namespace() {
    let facts = extract(vec![
        source("src/Item.cs", "namespace Shop.Stock;\nclass Item {}\n"),
        source(
            "src/Code.cs",
            "namespace Shop.Orders;\nclass Unclosed {\nclass Order { Stock.Item item; }\n",
        ),
    ]);
    let found: Vec<_> = facts
        .edges
        .iter()
        .map(|edge| (edge.from_package.as_str(), edge.raw_target.as_str()))
        .collect();
    assert_eq!(found, [("csharp:Shop.Orders", "Shop.Stock.Item")]);
}

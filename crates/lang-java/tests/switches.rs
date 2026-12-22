mod common;

use common::{extract, source};

/// The nesting depth and the complexity of a method with this body.
fn score(body: &str) -> (u32, u32) {
    let facts = extract(vec![source(
        "src/App.java",
        &format!("class App {{ int work(int n, int m) {{ {body} }} }}"),
    )]);
    let work = &facts.functions[0];
    (work.nesting_depth, work.cyclomatic_complexity)
}

#[test]
fn a_switch_counts_its_branches_once() {
    let groups = "switch (n) { case 1: x(); break; case 2: x(); break; case 3: x(); break; default: x(); } return 0;";
    assert_eq!(score(groups), (1, 4));
    let rules = "return switch (n) { case 1 -> 1; case 2 -> 2; case 3 -> 3; default -> 0; };";
    assert_eq!(score(rules), (1, 4));
}

#[test]
fn a_switch_with_nine_branches_is_below_the_default_limit() {
    let cases: String = (1..=8).map(|n| format!("case {n} -> {n}; ")).collect();
    let body = format!("return switch (n) {{ {cases} default -> 0; }};");
    assert_eq!(score(&body), (1, 9));
}

#[test]
fn a_nested_switch_adds_its_own_branches_only() {
    let groups = "switch (n) { case 1: switch (m) { case 1: x(); break; case 2: x(); break; default: x(); } break; case 2: x(); break; default: x(); } return 0;";
    assert_eq!(score(groups), (2, 5));
    let rules = "return switch (n) { case 1 -> switch (m) { case 1 -> 1; case 2 -> 2; default -> 3; }; case 2 -> 4; default -> 0; };";
    assert_eq!(score(rules), (2, 5));
}

#[test]
fn a_switch_in_the_selector_adds_its_own_branches_only() {
    let body = "return switch (switch (n) { case 1 -> 1; case 2 -> 2; default -> 3; }) { case 1 -> 1; default -> 0; };";
    assert_eq!(score(body).1, 4);
}

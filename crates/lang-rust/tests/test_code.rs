//! Which Rust imports are marked as test code.

#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use extract::extract_root;
use project::{write_crate, TempProject};

/// The targets in test code and those in production code, both sorted. Paths into
/// `std` stand for libraries, which are not resolved.
fn targets(files: &[(&str, &str)]) -> (Vec<String>, Vec<String>) {
    let project = TempProject::new();
    write_crate(&project.root, "demo", files);
    let facts = extract_root(&project.root);
    let edges = facts.edges.iter().map(|it| (it.in_test, &it.raw_target));
    let libraries = facts.unresolved.iter().map(|it| (it.in_test, &it.target));
    let mut all: Vec<_> = edges.chain(libraries).collect();
    all.sort();
    let (test, production): (Vec<_>, Vec<_>) = all.into_iter().partition(|(in_test, _)| *in_test);
    let names = |list: Vec<(bool, &String)>| list.into_iter().map(|it| it.1.clone()).collect();
    (names(test), names(production))
}

#[test]
fn every_kind_of_dependency_below_a_gate_is_test_code() {
    let (test, production) = targets(&[
        ("src/a.rs", "pub fn open() {}\npub struct A;\n"),
        ("src/b.rs", "pub fn open() {}\npub struct B;\n"),
        (
            "src/lib.rs",
            "mod a;
mod b;
use a::A;
pub fn run(_: A) { std::mem::drop(1); crate::b::open(); }
#[cfg(test)]
use crate::b::B;
#[cfg(test)]
extern crate proptest;
#[cfg(test)]
mod tests {
    use super::a::A;
    use std::fs;
    #[test]
    fn opens() { crate::a::open(); assert!(crate::b::open() == ()); }
}
",
        ),
    ]);
    assert_eq!(
        test,
        [
            "crate::a::open",
            "crate::b::B",
            "crate::b::open",
            "extern crate proptest",
            "mod tests",
            "std::fs",
            "super::a::A",
        ]
    );
    assert_eq!(
        production,
        ["a::A", "crate::b::open", "mod a", "mod b", "std::mem::drop"]
    );
}

#[test]
fn a_gate_covers_one_statement_field_or_match_arm() {
    let (test, production) = targets(&[(
        "src/lib.rs",
        "pub struct S {
    #[cfg(test)]
    spy: std::cell::Cell<u8>,
    name: std::rc::Rc<str>,
}
pub fn run(x: u8) {
    #[cfg(test)]
    std::fs::remove_file(\"a\");
    std::env::args();
    match x {
        #[cfg(test)]
        1 => std::process::abort(),
        _ => std::thread::yield_now(),
    }
}
#[tokio::test]
async fn waits() { std::time::Instant::now(); }
",
    )]);
    assert_eq!(
        test,
        [
            "std::cell::Cell",
            "std::fs::remove_file",
            "std::process::abort",
            "std::time::Instant::now",
            "tokio::test",
        ]
    );
    assert_eq!(
        production,
        ["std::env::args", "std::rc::Rc", "std::thread::yield_now"]
    );
}

#[test]
fn files_below_a_gated_mod_are_test_code() {
    let (test, production) = targets(&[
        (
            "src/lib.rs",
            "#[cfg(all(test, feature = \"std\"))]\nmod tests;\nmod shop;\n",
        ),
        ("src/tests.rs", "mod order;\n"),
        ("src/tests/order.rs", "use crate::shop::Shop;\n"),
        ("src/shop.rs", "mod inner;\nmod checks;\npub struct Shop;\n"),
        ("src/shop/inner.rs", "use super::Shop;\n"),
        ("src/shop/checks.rs", "#![cfg(test)]\nmod deep;\n"),
        ("src/shop/checks/deep.rs", "use std::fs;\n"),
    ]);
    assert_eq!(
        test,
        [
            "crate::shop::Shop",
            "mod deep",
            "mod order",
            "mod tests",
            "std::fs"
        ]
    );
    assert_eq!(
        production,
        ["mod checks", "mod inner", "mod shop", "super::Shop"]
    );
}

#[test]
fn a_file_that_production_also_names_is_production() {
    let shared = ("src/shared.rs", "mod part;\n");
    let part = ("src/shared/part.rs", "use std::fs;\n");
    let gated = "#[cfg(test)]\n#[path = \"shared.rs\"]\nmod fake;\n";
    let open = "#[path = \"shared.rs\"]\nmod shared;\n";
    for lib in [format!("{gated}{open}"), format!("{open}{gated}")] {
        let (test, production) = targets(&[("src/lib.rs", &lib), shared, part]);
        assert_eq!(test, ["mod fake"], "{lib}");
        assert_eq!(production, ["mod part", "mod shared", "std::fs"], "{lib}");
    }
}

#[test]
fn a_gate_for_more_than_test_builds_is_production() {
    let (test, production) = targets(&[(
        "src/lib.rs",
        "#[cfg(any(test, feature = \"mocks\"))]
mod mocks { use std::fs; }
#[cfg(not(test))]
mod real { use std::env; }
",
    )]);
    assert!(test.is_empty(), "{test:?}");
    assert_eq!(production, ["mod mocks", "mod real", "std::env", "std::fs"]);
}

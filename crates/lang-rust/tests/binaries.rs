//! Binaries of a package. Each is a crate of its own, also beside a library.

#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use archmonitor_plugin_api::LanguageFacts;
use extract::extract_root;
use project::{write_crate, TempProject};

fn facts_for(name: &str, files: &[(&str, &str)]) -> LanguageFacts {
    let project = TempProject::new();
    write_crate(&project.root, name, files);
    extract_root(&project.root)
}

/// Edges other than the module tree, as `(from, to, target)`, sorted.
fn use_edges(facts: &LanguageFacts) -> Vec<(&str, &str, &str)> {
    let edges = facts.edges.iter();
    let uses = edges.filter(|edge| !edge.raw_target.starts_with("mod "));
    let mut found: Vec<_> = uses
        .map(|edge| {
            (
                edge.from_package.as_str(),
                edge.to_package.as_str(),
                edge.raw_target.as_str(),
            )
        })
        .collect();
    found.sort();
    found
}

const MAIN: (&str, &str) = ("src/main.rs", "mod a;\nmod b;\nfn main() { a::run(); }\n");
const A: &str = "use crate::b::helper;\npub fn run() { helper(); }\npub fn back() {}\n";
const B: &str = "use crate::a::back;\npub fn helper() { back(); }\n";

#[test]
fn crate_in_a_binary_beside_a_library_stays_in_the_binary() {
    let binary = [MAIN, ("src/a.rs", A), ("src/b.rs", B)];
    let alone = facts_for("foo", &binary);
    assert_eq!(
        use_edges(&alone),
        [
            ("rust:foo", "rust:foo::a", "a::run"),
            ("rust:foo::a", "rust:foo::b", "crate::b::helper"),
            ("rust:foo::b", "rust:foo::a", "crate::a::back"),
        ]
    );
    let library = ("src/lib.rs", "pub fn lib_fn() {}\n");
    let beside = facts_for("foo", &[&binary[..], &[library]].concat());
    assert_eq!(
        use_edges(&beside),
        [
            ("rust:foo::bin::foo", "rust:foo::bin::foo::a", "a::run"),
            (
                "rust:foo::bin::foo::a",
                "rust:foo::bin::foo::b",
                "crate::b::helper"
            ),
            (
                "rust:foo::bin::foo::b",
                "rust:foo::bin::foo::a",
                "crate::a::back"
            ),
        ]
    );
}

#[test]
fn a_binary_reaches_its_library_by_name() {
    let facts = facts_for(
        "foo",
        &[
            ("src/lib.rs", "pub mod store;\n"),
            ("src/store.rs", "pub fn open() {}\n"),
            ("src/main.rs", "mod cli;\nfn main() { cli::run(); }\n"),
            ("src/cli.rs", "pub fn run() { foo::store::open(); }\n"),
        ],
    );
    assert_eq!(
        use_edges(&facts),
        [
            ("rust:foo::bin::foo", "rust:foo::bin::foo::cli", "cli::run"),
            (
                "rust:foo::bin::foo::cli",
                "rust:foo::store",
                "foo::store::open"
            ),
        ]
    );
}

#[test]
fn super_stops_at_the_root_of_a_binary() {
    let facts = facts_for(
        "foo",
        &[
            ("src/lib.rs", "pub fn lib_fn() {}\n"),
            (
                "src/main.rs",
                "mod a;\nmod b;\nuse self::a::run;\nfn main() { run(); super::lib_fn(); }\n",
            ),
            (
                "src/a.rs",
                "pub fn run() { super::b::helper(); super::super::lib_fn(); }\n",
            ),
            ("src/b.rs", "pub fn helper() {}\n"),
        ],
    );
    assert_eq!(
        use_edges(&facts),
        [
            (
                "rust:foo::bin::foo",
                "rust:foo::bin::foo::a",
                "self::a::run"
            ),
            (
                "rust:foo::bin::foo::a",
                "rust:foo::bin::foo::b",
                "super::b::helper"
            ),
        ]
    );
}

#[test]
fn a_file_that_no_mod_names_keeps_the_library_as_its_crate() {
    let facts = facts_for(
        "foo",
        &[
            (
                "src/lib.rs",
                "pub mod store;\nmacros::unix! { mod unix; }\n",
            ),
            ("src/store.rs", "pub struct Row;\n"),
            (
                "src/unix.rs",
                "use crate::store::Row;\npub fn row() -> Row { Row }\n",
            ),
            ("src/main.rs", "fn main() {}\n"),
        ],
    );
    // Nothing says which target compiles `src/unix.rs`. Most code is in the library.
    let uses: Vec<_> = use_edges(&facts)
        .into_iter()
        .filter(|(_, _, target)| *target == "crate::store::Row")
        .map(|(_, to, _)| to)
        .collect();
    assert_eq!(uses, ["rust:foo::store"]);
}

#[test]
fn a_directory_in_src_bin_is_a_binary() {
    let facts = facts_for(
        "shop",
        &[
            ("src/lib.rs", "pub mod store;\n"),
            ("src/store.rs", "pub fn open() {}\n"),
            (
                "src/bin/tool/main.rs",
                "mod args;\nmod cmd;\nfn main() { args::parse(); shop::store::open(); }\n",
            ),
            (
                "src/bin/tool/args.rs",
                "pub fn parse() { crate::cmd::run(); }\n",
            ),
            (
                "src/bin/tool/cmd/mod.rs",
                "pub fn run() { crate::args::parse(); }\n",
            ),
        ],
    );
    let packages: Vec<_> = facts.packages.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(
        packages,
        ["shop", "shop::store", "tool", "tool::args", "tool::cmd"]
    );
    assert_eq!(
        use_edges(&facts),
        [
            ("rust:tool", "rust:shop::store", "shop::store::open"),
            ("rust:tool", "rust:tool::args", "args::parse"),
            ("rust:tool::args", "rust:tool::cmd", "crate::cmd::run"),
            ("rust:tool::cmd", "rust:tool::args", "crate::args::parse"),
        ]
    );
}

//! Which crates of a Cargo workspace are read as its members.

#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use archmonitor_plugin_api::LanguageFacts;
use extract::extract_root;
use project::{write_crate, write_file, TempProject};
use std::path::Path;

/// A library in `dir` with one function, `f`, that runs `body`.
fn member(root: &Path, dir: &str, name: &str, body: &str) {
    let source = format!("pub fn f() {{ {body} }}\n");
    write_crate(&root.join(dir), name, &[("src/lib.rs", &source)]);
}

/// The crates that were found. Files of a crate that is no member end up in
/// no package, or in one below the root package.
fn crates(facts: &LanguageFacts) -> Vec<&str> {
    let roots = facts.packages.iter().filter(|it| it.parent.is_none());
    roots.map(|it| it.name.as_str()).collect()
}

fn depends_on(facts: &LanguageFacts, from: &str, to: &str) -> bool {
    let mut edges = facts.edges.iter();
    edges.any(|edge| edge.from_package.as_str() == from && edge.to_package.as_str() == to)
}

#[test]
fn a_member_glob_matches_one_directory_name_at_a_time() {
    let project = TempProject::new();
    let root = &project.root;
    let members = r#"["shop-*", "xtask", "plugins/*/core", "lib[12]", "tool?"]"#;
    write_file(
        root,
        "Cargo.toml",
        &format!("[workspace]\nmembers = {members}\n"),
    );
    member(root, "shop-api", "shop-api", "shop_db::f();");
    member(root, "shop-db", "shop-db", "shop_api::f();");
    member(root, "xtask", "xtask", "");
    member(root, "plugins/a/core", "a-core", "");
    member(root, "plugins/b/core", "b-core", "a_core::f();");
    member(root, "plugins/b/extra", "b-extra", "");
    member(root, "plugins/core", "plugins-core", "");
    member(root, "lib1", "lib1", "");
    member(root, "lib2", "lib2", "");
    member(root, "lib3", "lib3", "");
    member(root, "tools", "tools", "");
    member(root, "tool", "tool", "");
    let facts = extract_root(root);
    assert_eq!(
        crates(&facts),
        ["a_core", "b_core", "lib1", "lib2", "shop_api", "shop_db", "tools", "xtask"]
    );
    assert!(depends_on(&facts, "rust:shop_api", "rust:shop_db"));
    assert!(depends_on(&facts, "rust:shop_db", "rust:shop_api"));
    assert!(depends_on(&facts, "rust:b_core", "rust:a_core"));
}

#[test]
fn two_stars_match_directories_at_any_depth() {
    let project = TempProject::new();
    let root = &project.root;
    write_file(
        root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/**\"]\n",
    );
    member(root, "crates/api", "api", "");
    member(root, "crates/store/sql", "sql", "");
    member(root, "tools/gen", "gen", "");
    assert_eq!(crates(&extract_root(root)), ["api", "sql"]);
}

#[test]
fn exclude_takes_a_directory_and_all_below_it_out() {
    let project = TempProject::new();
    let root = &project.root;
    write_file(
        root,
        "Cargo.toml",
        r#"[workspace]
members = ["crates/*", "crates/deep/*", "tools/gen"]
exclude = ["crates/old", "crates/deep", "tools", "crates/n*"]
"#,
    );
    member(root, "crates/api", "api", "");
    member(root, "crates/old", "old", "");
    member(root, "crates/deep/a", "deep-a", "");
    // Cargo reads no globs in `exclude`, so `crates/n*` names no directory.
    member(root, "crates/new", "new", "");
    // `members` names this one in full, which counts for more than `tools`.
    member(root, "tools/gen", "gen", "");
    assert_eq!(crates(&extract_root(root)), ["api", "gen", "new"]);
}

#[test]
fn path_dependencies_below_the_workspace_are_members() {
    let project = TempProject::new();
    let root = &project.root;
    write_crate(
        root,
        "app",
        &[(
            "src/main.rs",
            "fn main() { helper::f(); ext::f(); unlisted::f(); }\n",
        )],
    );
    let package = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n";
    let rest = r#"
[workspace]
exclude = ["vendor"]

[workspace.dependencies]
shared = { path = "libs/shared" }

[dependencies]
helper = { path = "helper" }
ext = { path = "vendor/ext" }
serde = "1"
"#;
    write_file(root, "Cargo.toml", &format!("{package}{rest}"));
    member(root, "helper", "helper", "my_core::f(); shared::f();");
    let package = "[package]\nname = \"helper\"\nversion = \"0.1.0\"\n";
    let rest = r#"
[dependencies]
my-core = { path = "../libs/core" }
shared = { workspace = true }
serde = { workspace = true }

[dev-dependencies.testkit]
path = "../libs/testkit"

[target.'cfg(unix)'.build-dependencies]
gen = { path = "../tools/gen" }
"#;
    write_file(root, "helper/Cargo.toml", &format!("{package}{rest}"));
    member(root, "libs/core", "my-core", "");
    member(root, "libs/shared", "shared", "");
    member(root, "libs/testkit", "testkit", "");
    member(root, "tools/gen", "gen", "");
    member(root, "vendor/ext", "ext", "");
    member(root, "unlisted", "unlisted", "");
    let facts = extract_root(root);
    assert_eq!(
        crates(&facts),
        ["app", "gen", "helper", "my_core", "shared", "testkit"]
    );
    assert!(depends_on(&facts, "rust:app", "rust:helper"));
    assert!(depends_on(&facts, "rust:helper", "rust:my_core"));
    assert!(depends_on(&facts, "rust:helper", "rust:shared"));
}

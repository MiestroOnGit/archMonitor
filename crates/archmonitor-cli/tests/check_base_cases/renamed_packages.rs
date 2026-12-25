//! Findings about packages that a change moves or renames.

use super::*;

const A: &str = "from app.b import y\nX = 1\nX2 = 2\nX3 = 3\n";
const B: &str = "from app.a import x\nY = 1\nY2 = 2\nY3 = 3\n";

fn cycles(root: &str) -> String {
    format!("version: 1\nseverity: error\nroots: [{root}]\nrules:\n  no_package_cycles: true\n")
}

/// `from` may not use `to`.
fn forbidden(from: &str, to: &str) -> String {
    let pair = format!("{{from: \"{from}\", to: \"{to}\"}}");
    let rule = format!("rules:\n  forbidden_dependencies:\n    forbidden: [{pair}]\n");
    format!("version: 1\nseverity: error\nroots: [src]\n{rule}")
}

fn python(config: &str) -> Repository {
    let c = ("src/app/c/z.py", "z = 1\n");
    Repository::new(&[
        (CONFIG, config),
        ("src/app/a/x.py", A),
        ("src/app/b/y.py", B),
        c,
    ])
}

#[test]
fn an_old_cycle_stays_old_when_a_package_of_it_gets_another_name() {
    let repository = python(&cycles("src"));
    repository.git(&["mv", "src/app/b", "src/app/storage"]);
    repository.write("src/app/a/x.py", &A.replace("app.b", "app.storage"));
    repository.check().success().stdout(contains(KNOWN));
    // One more package on the cycle is new.
    repository.write("src/app/c/z.py", "from app.a import x\n");
    repository.write("src/app/a/w.py", "from app.c import z\n");
    let new = "new in this change: src/app/a -> src/app/c, src/app/c -> src/app/a";
    repository.check().code(1).stdout(contains(new));
}

#[test]
fn an_old_cycle_stays_old_when_the_code_moves_into_a_source_root() {
    let files = [
        ("app/a/x.py", A),
        ("app/b/y.py", B),
        ("setup.py", "s = 1\n"),
    ];
    let config = cycles(".");
    let repository = Repository::new(&[files.as_slice(), &[(CONFIG, &config)]].concat());
    fs::create_dir(repository.path().join("src")).unwrap();
    repository.git(&["mv", "app", "src/app"]);
    repository.write(CONFIG, &cycles("src"));
    repository.check().success().stdout(contains(KNOWN));
}

#[test]
fn an_old_forbidden_dependency_stays_old_when_the_config_follows_a_renamed_package() {
    let repository = python(&forbidden("src/app/a/**", "src/app/b/**"));
    repository.git(&["mv", "src/app/b", "src/app/storage"]);
    repository.write("src/app/a/x.py", &A.replace("app.b", "app.storage"));
    repository.write(CONFIG, &forbidden("src/app/a/**", "src/app/storage/**"));
    repository.check().success().stdout(contains(KNOWN));
    repository.write("src/app/a/w.py", "from app.storage import y\n");
    let message = "src/app/a/w.py:1 package src/app/a: package src/app/a is forbidden";
    let old = contains("src/app/a/x.py").not();
    repository
        .check()
        .code(1)
        .stdout(contains(message).and(old));
}

#[test]
fn a_package_that_moves_to_a_forbidden_place_is_new() {
    let repository = python(&forbidden("src/app/domain/**", "src/app/b/**"));
    repository.git(&["mv", "src/app/a", "src/app/domain"]);
    let message = "package src/app/domain is forbidden from depending on package src/app/b";
    repository.check().code(1).stdout(contains(message));
}

#[test]
fn an_old_cycle_stays_old_when_only_the_namespace_changes() {
    let class = |own: &str, other: &str| {
        format!("using X.{other};\nnamespace X.{own};\npublic class {own}1 {{ {other}1 it; }}\n")
    };
    let config = cycles("src");
    let (a, b) = (class("A", "B"), class("B", "A"));
    let repository = Repository::new(&[(CONFIG, &config), ("src/A.cs", &a), ("src/B.cs", &b)]);
    repository.write("src/A.cs", &a.replace("X.B", "X.Store"));
    repository.write("src/B.cs", &b.replace("X.B", "X.Store"));
    repository.check().success().stdout(contains(KNOWN));
}

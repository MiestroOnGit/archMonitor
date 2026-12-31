use super::super::{
    commit, definition, index, only_cart, use_of, Document, Project, CART_TOTAL, ORDER_TOTAL, SHOP,
};
use predicates::str::contains;
use std::{env, fs, path::Path};

fn initial() -> Project {
    let project = Project::managed();
    let original = format!("{SHOP}new Cart().total();\n");
    project.write("src/shop.js", original.as_bytes());
    let both = Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
            use_of(2, 29, ORDER_TOTAL),
            use_of(4, 11, CART_TOTAL),
        ],
    );
    project.write("sample", &index("file:///code", &[both]));
    commit(&project);
    project
}

pub(super) fn compare(project: &Project, dir: Option<&Path>) -> assert_cmd::assert::Assert {
    let mut cmd = project.command("check");
    let tools = project.0.path().join("tools");
    let path = env::var_os("PATH").unwrap();
    let dirs = std::iter::once(tools).chain(env::split_paths(&path));
    cmd.env("PATH", env::join_paths(dirs).unwrap())
        .args(["--base", "main"]);
    if let Some(export) = dir {
        cmd.arg("--base-scip").arg(export);
    }
    cmd.assert()
}

#[test]
fn an_edit_can_make_an_overload_unused_in_a_paired_check() {
    let p = initial();
    let export = p.1.path().join("original");
    p.command("index")
        .arg("--export")
        .arg(&export)
        .assert()
        .success();
    p.write("src/shop.js", SHOP.as_bytes());
    p.write("sample", &index("file:///code", &[super::shop()]));
    compare(&p, None).code(1).stdout(only_cart());
    compare(&p, Some(&export)).code(1).stdout(only_cart());
    assert_eq!(p.calls(), 2);
    let blob = fs::read_dir(&export)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|s| s == "scip"))
        .unwrap();
    fs::write(blob, b"damaged").unwrap();
    compare(&p, Some(&export))
        .code(2)
        .stderr(contains("damaged SCIP snapshot"));
    assert_eq!(p.calls(), 2);
}

#[test]
fn snapshot_must_match_the_actual_base_inputs() {
    let p = initial();
    p.write("package.json", b"{\"name\":\"other\"}");
    let export = p.1.path().join("wrong");
    p.command("index")
        .arg("--export")
        .arg(&export)
        .assert()
        .success();
    compare(&p, Some(&export))
        .code(2)
        .stderr(contains("inputs do not match"));
}

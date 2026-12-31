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
    compare_command(project, dir).assert()
}

pub(super) fn compare_command(project: &Project, dir: Option<&Path>) -> assert_cmd::Command {
    let mut cmd = project.command("check");
    let tools = project.0.path().join("tools");
    let path = env::var_os("PATH").unwrap();
    let dirs = std::iter::once(tools).chain(env::split_paths(&path));
    cmd.env("PATH", env::join_paths(dirs).unwrap())
        .args(["--base", "main"]);
    if let Some(export) = dir {
        cmd.arg("--base-scip").arg(export);
    }
    cmd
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

#[test]
fn a_missing_call_on_an_unchanged_line_is_not_a_new_finding() {
    let p = Project::managed();
    let file = Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
        ],
    );
    p.write("sample", &index("file:///code", &[file]));
    commit(&p);
    let export = p.1.path().join("base");
    p.command("index")
        .arg("--export")
        .arg(&export)
        .assert()
        .success();
    p.write(
        "src/shop.js",
        format!("{SHOP}// unrelated edit\n").as_bytes(),
    );
    p.write("sample", &index("file:///code", &[super::shop()]));
    compare(&p, None).success().stdout(contains(super::PASSED));
    compare(&p, Some(&export))
        .success()
        .stdout(contains(super::PASSED));
}

#[test]
fn a_partial_build_cannot_export_the_last_successful_manifest() {
    let p = initial();
    p.build_index();
    p.write("src/extra.js", b"export const extra = 1;\n");
    let export = p.1.path().join("partial");
    p.command("index")
        .arg("--export")
        .arg(&export)
        .assert()
        .code(2)
        .stderr(contains("incomplete SCIP build"));
    assert!(!export.exists());
}

#[test]
fn a_failed_publish_keeps_the_previous_generation() {
    let p = initial();
    let file = p.build_index();
    p.write("src/shop.js", SHOP.as_bytes());
    p.write("sample", &index("file:///code", &[super::shop()]));
    compare(&p, None).code(1).stdout(only_cart());
    let saved = file.with_extension("saved");
    fs::rename(&file, &saved).unwrap();
    fs::create_dir(&file).unwrap();
    p.write(
        "src/shop.js",
        format!("{SHOP}// unrelated edit\n").as_bytes(),
    );
    compare(&p, None).code(2);
    fs::remove_dir(&file).unwrap();
    fs::rename(saved, file).unwrap();
    p.write("src/shop.js", SHOP.as_bytes());
    compare(&p, None).code(1).stdout(only_cart());
}

fn add_client(p: &Project) -> String {
    p.write(
        "archmonitor.yaml",
        super::RULE.replace("[src]", "[.]").as_bytes(),
    );
    p.write("client/package.json", b"{}");
    p.write("client/src/shop.js", SHOP.as_bytes());
    // The indexer can see the checkout through a symlink, like /var on macOS.
    let link = p.1.path().join("checkout");
    std::os::unix::fs::symlink(p.0.path(), &link).unwrap();
    let root = format!("file://{}", link.display());
    let client = format!("{root}/client");
    p.write("client/sample", &index(&client, &[super::shop()]));
    p.executable(
        "tools/scip-typescript",
        r#"#!/bin/sh
for arg do last="$arg"; done
/bin/cp sample "$last"
"#,
    );
    root
}

#[test]
fn a_snapshot_cannot_swap_the_roots_of_two_identical_projects() {
    let p = Project::managed();
    let root = add_client(&p);
    p.write("sample", &index(&root, &[super::shop()]));
    commit(&p);
    let dir = p.1.path().join("export");
    p.command("index")
        .arg("--export")
        .arg(&dir)
        .assert()
        .success();
    compare(&p, Some(&dir)).success();

    let path = dir.join("snapshot.json");
    let mut snapshot: serde_json::Value =
        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut roots = snapshot["roots"].as_object_mut().unwrap().values_mut();
    std::mem::swap(roots.next().unwrap(), roots.next().unwrap());
    fs::write(path, snapshot.to_string()).unwrap();
    compare(&p, Some(&dir))
        .code(2)
        .stderr(contains("SCIP project root"));
}

#[test]
fn a_gap_in_an_independent_build_does_not_hide_an_unused_overload() {
    let p = initial();
    let root = add_client(&p);
    let client = format!("{root}/client");
    let full = Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
            use_of(2, 29, ORDER_TOTAL),
            use_of(4, 11, CART_TOTAL),
        ],
    );
    p.write("sample", &index(&root, &[full]));
    commit(&p);
    let dir = p.1.path().join("export");
    p.command("index")
        .arg("--export")
        .arg(&dir)
        .assert()
        .success();
    p.write("src/shop.js", SHOP.as_bytes());
    p.write("sample", &index(&root, &[super::shop()]));
    let partial = Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
        ],
    );
    p.write("client/sample", &index(&client, &[partial]));
    compare(&p, Some(&dir)).code(1).stdout(only_cart());
}

#[test]
fn a_missing_link_elsewhere_in_the_same_job_keeps_the_unused_overload() {
    let p = initial();
    p.build_index();
    p.write("src/shop.js", SHOP.as_bytes());
    // An extra occurrence for the unchanged call to show has nothing to do with total.
    let shop = Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
            use_of(2, 29, ORDER_TOTAL),
            crate::index::token(3, 0, 4, "local 0", false),
        ],
    );
    p.write("sample", &index("file:///code", &[shop]));
    compare(&p, None).code(1).stdout(only_cart());
    compare_command(&p, None)
        .arg("--verbose")
        .assert()
        .code(1)
        .stdout(only_cart());
}

#[test]
fn a_new_independent_job_keeps_the_original_paired_answers() {
    added_job(false, None);
    added_job(false, Some("../../../outside/shop.js"));
}

#[test]
fn a_new_overlapping_job_cannot_supply_one_sided_evidence() {
    added_job(true, None);
    added_job(false, Some("../shop.js"));
}

fn added_job(overlap: bool, sibling: Option<&str>) {
    let p = initial();
    let dir = p.1.path().join("export");
    p.command("index")
        .arg("--export")
        .arg(&dir)
        .assert()
        .success();
    p.write("src/shop.js", SHOP.as_bytes());
    let root = format!("file://{}", p.0.path().display());
    p.write("sample", &index(&root, &[super::shop()]));
    if overlap {
        let dual = Document::new(
            "src/client/fresh.js",
            &[crate::index::token(0, 13, 18, "local 0", true)],
        );
        p.write("sample", &index(&root, &[super::shop(), dual]));
    }
    p.write("src/client/package.json", b"{}");
    p.write("src/client/fresh.js", b"export const fresh = 1;\n");
    let file = Document::new(
        "fresh.js",
        &[crate::index::token(0, 13, 18, "local 0", true)],
    );
    let mut docs = vec![file];
    if let Some(path) = sibling {
        docs.push(Document::new(path, &[]));
    }
    p.write(
        "src/client/sample",
        &index(&format!("{root}/src/client"), &docs),
    );
    p.executable(
        "tools/scip-typescript",
        r#"#!/bin/sh
for arg do last="$arg"; done
/bin/cp sample "$last"
"#,
    );
    // New jobs always need an explicit opt-in in the checkout.
    p.command("index").assert().success();
    if overlap || sibling == Some("../shop.js") {
        compare(&p, Some(&dir))
            .code(2)
            .stderr(contains("cannot use --base-scip"));
    } else {
        compare(&p, Some(&dir))
            .code(1)
            .stdout(only_cart())
            .stdout(contains("unmatched"));
    }
}

#[test]
fn narrowing_the_policy_keeps_links_for_the_remaining_files() {
    let p = initial();
    p.write("src/notice.js", b"export const notice = 1;\n");
    let original = Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
            use_of(2, 29, ORDER_TOTAL),
            use_of(4, 11, CART_TOTAL),
        ],
    );
    let notice = Document::new(
        "src/notice.js",
        &[crate::index::token(0, 13, 19, "local 0", true)],
    );
    p.write("sample", &index("file:///code", &[original, notice]));
    commit(&p);
    let dir = p.1.path().join("export");
    p.command("index")
        .arg("--export")
        .arg(&dir)
        .assert()
        .success();
    p.write(
        "archmonitor.yaml",
        format!("{}exclude: [src/notice.js]\n", super::RULE).as_bytes(),
    );
    p.write("src/shop.js", SHOP.as_bytes());
    p.write("sample", &index("file:///code", &[super::shop()]));
    compare(&p, Some(&dir)).code(1).stdout(only_cart());
    compare_command(&p, Some(&dir))
        .arg("--require-scip-links")
        .assert()
        .code(1)
        .stdout(only_cart());
}

#[test]
fn a_lost_library_relationship_alone_is_not_a_change_to_the_code() {
    let p = Project::managed();
    let mut shop = super::shop();
    let library = "scip-typescript npm library 1.0.0 `index.d.ts`/Price#total().";
    shop.relations
        .push(crate::index::relation(CART_TOTAL, library));
    p.write("sample", &index("file:///code", &[shop]));
    commit(&p);
    p.build_index();
    p.write(
        "src/shop.js",
        format!("{SHOP}// unrelated edit\n").as_bytes(),
    );
    p.write("sample", &index("file:///code", &[super::shop()]));
    compare(&p, None).success();
}

#[test]
fn the_base_snapshot_checks_settings_before_paths_are_rewritten() {
    let p = initial();
    let root = p.0.path().display();
    let commands = format!(r#"[ {{ "file": "{root}/example.c", "directory": "{root}" }} ]"#);
    p.write("compile_commands.json", commands.as_bytes());
    commit(&p);
    let export = p.1.path().join("original");
    p.command("index")
        .arg("--export")
        .arg(&export)
        .assert()
        .success();
    compare(&p, Some(&export)).success();
    p.write("compile_commands.json", b"[]");
    commit(&p);
    compare(&p, Some(&export))
        .code(2)
        .stderr(contains("inputs do not match"));
}

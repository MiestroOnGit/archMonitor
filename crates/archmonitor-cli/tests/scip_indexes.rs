//! SCIP coverage, graph queries and unused code.

#[path = "scip_indexes/graph.rs"]
mod graph;
#[path = "scip_indexes/index.rs"]
mod index;
#[path = "scip_indexes/jvm.rs"]
mod jvm;
#[path = "scip_indexes/queries.rs"]
mod queries;

use assert_cmd::{assert::Assert, cargo::cargo_bin_cmd};
use index::{definition, index, relation, use_of, Document};
use predicates::{prelude::*, str::contains};
use std::fs;
use std::process::Command;
use tempfile::TempDir;

const RULE: &str = "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_unused_code: true\n";
const WITH_INDEX: &str = "scip:\n  indexes: [build/index.scip]\n";
const PASSED: &str = "0 error(s), 0 warning(s)";

/// Only an index can tell what `value` is.
const SHOP: &str = "class Cart { total() {} }
class Order { total() {} }
function show(value) { value.total(); }
show(new Order()); new Cart();
";
const CART_TOTAL: &str = "scip-typescript npm shop 1.0.0 src/`shop.js`/Cart#total().";
const ORDER_TOTAL: &str = "scip-typescript npm shop 1.0.0 src/`shop.js`/Order#total().";

fn shop() -> Document {
    Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
            use_of(2, 29, ORDER_TOTAL),
        ],
    )
}

struct Project(TempDir, TempDir);

impl Project {
    fn new(config: &str) -> Self {
        let project = Self(TempDir::new().unwrap(), TempDir::new().unwrap());
        project.write("archmonitor.yaml", config.as_bytes());
        project.write("src/shop.js", SHOP.as_bytes());
        project
    }

    fn write(&self, path: &str, contents: &[u8]) {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn check(&self, args: &[&str]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command
            .env("XDG_CACHE_HOME", self.1.path())
            .current_dir(self.0.path())
            .arg("check")
            .args(args);
        command.assert()
    }
}

fn commit(project: &Project) {
    for args in [
        &["init", "-q", "-b", "main"][..],
        // The base must have the same line endings as the files this fixture wrote.
        &["config", "--local", "core.autocrlf", "false"],
        &["add", "-A"],
        &["commit", "-q", "-m", "state"],
    ] {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        command.current_dir(project.0.path());
        // A hook that runs the tests must not lend them its repository.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            command.env_remove(name);
        }
        let output = command.args(identity).args(args).output().unwrap();
        assert!(output.status.success(), "git {args:?}");
    }
}

fn only_cart() -> impl Predicate<str> {
    let cart = contains("function Cart.total is never used");
    cart.and(contains("Order.total").not())
}

#[test]
fn an_index_tells_which_class_a_value_has() {
    let project = Project::new(&format!("{RULE}{WITH_INDEX}"));
    let missing = "note the SCIP index build/index.scip does not exist";
    let without = project.check(&[]).success();
    without.stdout(contains(PASSED).and(contains(missing)));
    project.write("build/index.scip", &index("file:///code", &[shop()]));
    project.check(&[]).code(1).stdout(only_cart());
}

#[test]
fn the_command_line_can_name_an_index() {
    let project = Project::new(RULE);
    project.write("other.scip", &index("file:///code", &[shop()]));
    project
        .check(&["--scip", "other.scip"])
        .code(1)
        .stdout(only_cart());
    // A name on the command line is a mistake if there is no such file.
    let missing = project.check(&["--scip", "missing.scip"]);
    missing.code(2).stderr(contains("missing.scip"));
}

#[test]
fn a_file_of_another_kind_is_an_error() {
    let project = Project::new(RULE);
    project.write("other.scip", b"{\"documents\": []}");
    let other = project.check(&["--scip", "other.scip"]);
    other.code(2).stderr(contains("is no SCIP index"));
    let whole = index("file:///code", &[shop()]);
    project.write("other.scip", &whole[..whole.len() - 9]);
    let cut_off = project.check(&["--scip", "other.scip"]);
    cut_off.code(2).stderr(contains("cut off"));
}

#[test]
fn an_index_may_be_about_a_directory_of_the_project_or_a_larger_one() {
    let project = Project::new(RULE);
    let mut below = shop();
    below.path = "shop.js".into();
    project.write("below.scip", &index("file:///home/ci/src", &[below]));
    project
        .check(&["--scip", "below.scip"])
        .code(1)
        .stdout(only_cart());

    let name = project.0.path().file_name().unwrap();
    let mut above = shop();
    above.path = format!("{}/src/shop.js", name.to_string_lossy());
    project.write("above.scip", &index("file:///home/ci", &[above]));
    project
        .check(&["--scip", "above.scip"])
        .code(1)
        .stdout(only_cart());
}

#[test]
fn an_index_that_does_not_fit_gets_a_note() {
    let project = Project::new(RULE);
    project.write("one.scip", &index("file:///code", &[shop()]));
    project.write("src/shop.js", format!("\n\n\n{SHOP}").as_bytes());
    let note = "note the SCIP indexes do not fit 1 of 1 files, such as src/shop.js";
    let stale = project.check(&["--scip", "one.scip"]);
    stale.success().stdout(contains(note).and(contains(PASSED)));

    let mut other = shop();
    other.path = "lib/other.js".into();
    project.write("one.scip", &index("file:///code", &[other]));
    let note = "note the SCIP indexes are about no file of this project";
    project
        .check(&["--scip", "one.scip"])
        .success()
        .stdout(contains(note));
}

#[test]
fn an_index_without_the_rule_gets_a_note() {
    let project = Project::new(&RULE.replace("true", "false"));
    project.write("one.scip", &index("file:///code", &[shop()]));
    let note = "note no enabled rule reads SCIP indexes";
    let off = project.check(&["--scip", "one.scip"]);
    off.success().stdout(contains(note));
}

#[test]
fn an_index_makes_nothing_new_in_a_file_that_a_change_edits() {
    let project = Project::new(&format!("{RULE}{WITH_INDEX}"));
    project.write(".gitignore", b"build/\n");
    project.write("build/index.scip", &index("file:///code", &[shop()]));
    commit(&project);
    // A build wrote the index again, and it fits the new code only.
    project.write("src/shop.js", format!("// New\n{SHOP}").as_bytes());
    let moved = [
        definition(1, 13, CART_TOTAL),
        definition(2, 14, ORDER_TOTAL),
        use_of(3, 29, ORDER_TOTAL),
    ];
    let moved = Document::new("src/shop.js", &moved);
    project.write("build/index.scip", &index("file:///code", &[moved]));
    project.check(&[]).code(1).stdout(only_cart());
    let change = project.check(&["--base", "main"]);
    change.success().stdout(contains(PASSED));
}

#[test]
fn a_method_that_implements_one_of_a_library_is_used() {
    let project = Project::new(RULE);
    let mut shop = shop();
    let library = "scip-typescript npm library 1.0.0 `index.d.ts`/Price#total().";
    shop.relations = vec![relation(CART_TOTAL, library)];
    project.write("one.scip", &index("file:///code", &[shop]));
    let known = project.check(&["--scip", "one.scip"]);
    known.success().stdout(contains(PASSED));
}

#[test]
fn columns_may_count_bytes_or_utf_16_units() {
    let line = "/* é𝄞 */ ";
    let project = Project::new(RULE);
    project.write(
        "src/shop.js",
        SHOP.replace("class", &format!("{line}class")).as_bytes(),
    );
    for (encoding, wide) in [
        (1, line.len()),
        (2, line.encode_utf16().count()),
        (3, line.chars().count()),
    ] {
        let wide = u32::try_from(wide).unwrap();
        let mut shop = Document::new(
            "src/shop.js",
            &[
                definition(0, 13 + wide, CART_TOTAL),
                definition(1, 14 + wide, ORDER_TOTAL),
                use_of(2, 29, ORDER_TOTAL),
            ],
        );
        shop.encoding = encoding;
        project.write("one.scip", &index("file:///code", &[shop]));
        project
            .check(&["--scip", "one.scip"])
            .code(1)
            .stdout(only_cart().and(contains("do not fit").not()));
    }
}

#[test]
fn off_ignores_configured_and_command_line_indexes() {
    let project = Project::new(&format!(
        "{RULE}scip:\n  mode: off\n  indexes: [shop.scip]\n"
    ));
    project.write("shop.scip", &index("file:///code", &[shop()]));
    project
        .check(&["--scip", "missing.scip"])
        .success()
        .stdout(contains(PASSED));
}

#[test]
fn required_checks_coverage_even_when_findings_cannot_fail_the_run() {
    let project = Project::new(&format!("{RULE}scip:\n  mode: required\n"));
    let args = ["--scip", "shop.scip", "--fail-on", "never"];
    project
        .check(&[])
        .code(2)
        .stderr(contains("cover no source files"));
    for doc in [
        Document::new("src/shop.js", &[]),
        Document::new("other.js", &[]),
    ] {
        project.write("shop.scip", &index("file:///code", &[doc]));
        project
            .check(&args)
            .code(2)
            .stderr(contains("cover no source files"));
    }
    project.write("shop.scip", &index("file:///code", &[shop()]));
    project.check(&args).success().stdout(only_cart());
    project.write("src/shop.js", format!("\n\n\n{SHOP}").as_bytes());
    project
        .check(&args)
        .code(2)
        .stderr(contains("stale for src/shop.js"));
    project.write("src/shop.js", SHOP.as_bytes());
    project.write("src/next.js", b"function next() {}\n");
    project
        .check(&args)
        .code(2)
        .stderr(contains("1 of 2 files, missing src/next.js"));
}

#[test]
fn required_rejects_a_missing_configured_index_and_an_unknown_mode_is_an_error() {
    let project = Project::new(&format!(
        "{RULE}scip:\n  mode: required\n  indexes: [shop.scip]\n"
    ));
    project
        .check(&[])
        .code(2)
        .stderr(contains("required SCIP index shop.scip"));
    project.write("archmonitor.yaml", b"scip: {mode: always}\n");
    project.check(&[]).code(2).stderr(contains("always"));
}

#[cfg(unix)]
#[path = "scip_indexes/managed.rs"]
mod managed;

#[test]
fn a_conventional_index_is_optional_and_explicit_indexes_win() {
    let project = Project::new(RULE);
    project.write("index.scip", &index("file:///code", &[shop()]));
    project.check(&[]).code(1).stdout(only_cart());
    project.write("index.scip", b"invalid");
    project
        .check(&[])
        .success()
        .stdout(contains("ignoring index.scip"));
    project.write("named.scip", &index("file:///code", &[shop()]));
    project
        .check(&["--scip", "named.scip"])
        .code(1)
        .stdout(only_cart());
}

#[test]
fn a_local_index_root_settles_ties_between_equal_relative_paths() {
    let config = "roots: [.]\nscip: {mode: required, indexes: [first.scip, second.scip]}\n";
    let project = Project::new(config);
    project.write("my client/src/shop.js", SHOP.as_bytes());
    project.write("first.scip", &index("file:///code", &[shop()]));
    let check = |root: &std::path::Path| {
        let uri = format!("file://{}/my%20client", root.display());
        project.write("second.scip", &index(&uri, &[shop()]));
        project.check(&[]).success();
    };
    check(project.0.path());
    #[cfg(unix)]
    {
        let link = project.1.path().join("project");
        std::os::unix::fs::symlink(project.0.path(), &link).unwrap();
        check(&link);
    }
}

#[test]
fn an_occurrence_past_the_end_cannot_replace_a_baseline() {
    let config = format!("{RULE}scip: {{mode: required, indexes: [shop.scip]}}\n");
    let project = Project::new(&config);
    project.write("shop.scip", &index("file:///code", &[shop()]));
    let root = project.0.path();
    let baseline = || {
        let mut cmd = cargo_bin_cmd!("archmonitor");
        cmd.current_dir(root).arg("baseline").assert()
    };
    baseline().success();
    let path = root.join("archmonitor.baseline.json");
    let before = fs::read(&path).unwrap();
    let bad = Document::new("src/shop.js", &[use_of(99, 0, ORDER_TOTAL)]);
    project.write("shop.scip", &index("file:///code", &[bad]));
    baseline().code(2).stderr(contains("stale"));
    assert_eq!(fs::read(path).unwrap(), before);
}

#[test]
fn an_invalid_configured_index_is_optional_only_in_auto() {
    let project = Project::new(&format!("{RULE}{WITH_INDEX}"));
    project.write("build/index.scip", b"broken");
    project
        .check(&[])
        .success()
        .stdout(contains("ignoring optional SCIP index"));
    project.check(&["--scip", "build/index.scip"]).code(2);
}

#[test]
fn one_renamed_function_or_changed_reference_can_invalidate_a_document() {
    let config = format!("{RULE}scip: {{mode: required}}\n");
    let project = Project::new(&config);
    let cart = "scip-typescript npm shop 1.0.0 src/`shop.js`/Cart#";
    let order = "scip-typescript npm shop 1.0.0 src/`shop.js`/Order#";
    let doc = Document::new(
        "src/shop.js",
        &[
            definition(0, 6, cart),
            definition(1, 6, order),
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
            use_of(2, 29, ORDER_TOTAL),
            use_of(3, 9, order),
        ],
    );
    project.write("shop.scip", &index("file:///code", &[doc]));
    let args = ["--scip", "shop.scip", "--fail-on", "never"];
    project.check(&args).success().stdout(only_cart());
    for edited in [
        SHOP.replacen("total", "price", 1),
        SHOP.replace("new Order", "new Cart"),
    ] {
        project.write("src/shop.js", edited.as_bytes());
        project
            .check(&args)
            .code(2)
            .stderr(contains("stale for src/shop.js"));
    }
    project.write("archmonitor.yaml", RULE.as_bytes());
    project
        .check(&args)
        .success()
        .stdout(contains(PASSED))
        .stdout(contains("do not fit"));
}

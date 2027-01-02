//! The settings of `no_unused_code`, and how it works with a baseline and with
//! `check --base`.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use std::process::Command;
use tempfile::TempDir;

const RULE: &str = "version: 1\nroots: [src]\nseverity: error\nrules:\n  no_unused_code: true\n";
const PASSED: &str = "0 error(s), 0 warning(s)";

struct Project(TempDir);

impl Project {
    fn new(config: &str, files: &[(&str, &str)]) -> Self {
        let project = Self(TempDir::new().unwrap());
        project.write("archmonitor.yaml", config);
        for (path, contents) in files {
            project.write(path, contents);
        }
        project
    }

    fn write(&self, path: &str, contents: &str) {
        let path = self.0.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        command.current_dir(self.0.path()).args(identity).args(args);
        // A hook that runs the tests must not lend them its repository.
        for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            command.env_remove(name);
        }
        assert!(command.output().unwrap().status.success(), "git {args:?}");
    }

    fn commit(&self) {
        self.git(&["init", "-q", "-b", "main"]);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "state"]);
    }

    fn run(&self, args: &[&str]) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        command.current_dir(self.0.path()).args(args).assert()
    }

    fn check(&self) -> Assert {
        self.run(&["check"])
    }

    fn check_change(&self) -> Assert {
        self.run(&["check", "--base", "main"])
    }
}

fn with(setting: &str) -> String {
    RULE.replace(
        "no_unused_code: true",
        &format!("no_unused_code: {{ {setting} }}"),
    )
}

const CART: &str = "package shop;\nclass Cart {\n    int total() { return 1; }\n}\n";
const TOTAL: &str = "function shop.Cart.total() is never used";

#[test]
fn entry_points_name_what_other_code_calls() {
    let project = Project::new(RULE, &[("src/shop/Cart.java", CART)]);
    project.check().code(1).stdout(contains(TOTAL));
    for pattern in ["shop.Cart.total", "shop.Cart.*", "shop.**", "**.total"] {
        let config = with(&format!("entry_points: [\"{pattern}\"]"));
        project.write("archmonitor.yaml", &config);
        project.check().success().stdout(contains(PASSED));
    }
    project.write(
        "archmonitor.yaml",
        &with("entry_points: [\"shop.Order.*\"]"),
    );
    project.check().code(1).stdout(contains(TOTAL));
}

#[test]
fn the_name_of_an_override_is_an_entry_point_for_the_method_above() {
    let price = "package shop;\ninterface Price { int amount(); }\n";
    let fixed =
        "package shop;\nclass Fixed implements Price { public int amount() { return 1; } }\n";
    let files = [
        ("src/shop/Price.java", price),
        ("src/shop/Fixed.java", fixed),
    ];
    let project = Project::new(&with("entry_points: [\"shop.Fixed.amount\"]"), &files);
    project.check().success().stdout(contains(PASSED));
}

#[test]
fn code_of_tests_may_use_functions_but_is_not_reported() {
    let test = "package shop;\nclass CartTest {\n    void works() { new Cart().total(); }\n}\n";
    let files = [
        ("src/main/java/shop/Cart.java", CART),
        ("src/test/java/shop/CartTest.java", test),
    ];
    let project = Project::new(RULE, &files);
    project.check().success().stdout(contains(PASSED));
    project.write("archmonitor.yaml", &with("skip_tests: false"));
    let works = "function shop.CartTest.works() is never used";
    project.check().code(1).stdout(contains(works));
}

#[test]
fn a_use_counts_from_code_that_the_rule_leaves_out() {
    let main = "package app;\nclass Main {\n    void start() { new shop.Cart().total(); }\n}\n";
    let files = [("src/shop/Cart.java", CART), ("src/app/Main.java", main)];
    let project = Project::new(&with("exclude: [\"app\"]"), &files);
    project.check().success().stdout(contains(PASSED));
    // What the project excludes is not read, and so uses nothing.
    let config = format!("{RULE}exclude: [\"src/app/**\"]\n");
    project.write("archmonitor.yaml", &config);
    project.check().code(1).stdout(contains(TOTAL));
}

#[test]
fn the_active_rules_name_the_entry_points() {
    let project = Project::new(
        &with("entry_points: [\"shop.*\"]"),
        &[("src/shop/Cart.java", CART)],
    );
    let active = project.run(&["rules", "--active"]);
    active
        .success()
        .stdout(contains("called from outside: shop.*"));
}

#[test]
fn a_baseline_accepts_what_nothing_uses_now() {
    let project = Project::new(RULE, &[("src/shop/Cart.java", CART)]);
    project.run(&["baseline"]).success();
    project.check().success().stdout(contains(PASSED));
    let moved = format!(
        "// A comment\n{}",
        CART.replace("}\n}", "}\n    int size() { return 1; }\n}")
    );
    project.write("src/shop/Cart.java", &moved);
    let size = contains("function shop.Cart.size() is never used");
    project
        .check()
        .code(1)
        .stdout(size.and(contains(TOTAL).not()));
}

const MAIN: &str =
    "package shop;\nclass Main {\n    public static void main(String[] args) { new Cart().total(); }\n}\n";

#[test]
fn a_change_that_removes_the_last_use_is_reported() {
    let files = [("src/shop/Cart.java", CART), ("src/shop/Main.java", MAIN)];
    let project = Project::new(RULE, &files);
    project.commit();
    project.check_change().success().stdout(contains(PASSED));
    project.write(
        "src/shop/Main.java",
        &MAIN.replace(".total()", ".toString()"),
    );
    project.check_change().code(1).stdout(contains(TOTAL));
}

#[test]
fn what_was_unused_before_the_change_is_no_new_finding() {
    let project = Project::new(RULE, &[("src/shop/Cart.java", CART)]);
    project.commit();
    project.write("src/shop/Main.java", &MAIN.replace(".total()", ""));
    project.check_change().success();
    // The same function of another class is a new one.
    project.write("src/shop/Order.java", &CART.replace("Cart", "Order"));
    let order = contains("function shop.Order.total() is never used");
    project.check_change().code(1).stdout(order);
}

#[test]
fn an_unused_function_stays_known_when_its_package_gets_another_name() {
    let project = Project::new(RULE, &[("src/shop/Cart.java", CART)]);
    project.commit();
    fs::create_dir(project.0.path().join("src/store")).unwrap();
    project.git(&["mv", "src/shop/Cart.java", "src/store/Cart.java"]);
    project.write("src/store/Cart.java", &CART.replace("shop", "store"));
    project.check_change().success();
    let more = CART
        .replace("shop", "store")
        .replace("}\n}", "}\n    int size() { return 1; }\n}");
    project.write("src/store/Cart.java", &more);
    let size = contains("function store.Cart.size() is never used");
    project.check_change().code(1).stdout(size);
}

#[test]
fn test_only_reports_the_loss_of_the_last_production_use() {
    let test = "package shop; class TestCart { void works() { new Cart().total(); } }";
    let main = "package shop; class App { public static void main(String[] args) { new Cart().total(); } }";
    let project = Project::new(
        &with("test_only: true"),
        &[
            ("src/Cart.java", CART),
            ("src/TestCart.java", test),
            ("src/App.java", main),
        ],
    );
    project.check().success().stdout(contains(PASSED));
    project.commit();
    project.write("src/App.java", "package shop; class App {}");
    let message = "shop.Cart.total() is used only by tests";
    project.check_change().code(1).stdout(contains(message));
    project.run(&["baseline"]).success();
    project.check().success().stdout(contains(PASSED));
    project.write("src/TestCart.java", "package shop; class TestCart {}");
    project
        .check()
        .code(1)
        .stdout(contains(TOTAL).and(contains(message).not()));
    project.write("src/TestCart.java", test);
    project.write(
        "archmonitor.yaml",
        &with("test_only: true, entry_points: ['shop.Cart.total']"),
    );
    project
        .run(&["check", "--no-baseline"])
        .success()
        .stdout(contains(PASSED));
}

#[test]
fn mixed_rust_tests_and_custom_test_paths_do_not_supply_production_uses() {
    let project = Project::new(
        &with("test_only: true"),
        &[("src/lib.rs", "fn read() {}\n#[test] fn works() { read(); }")],
    );
    project
        .check()
        .code(1)
        .stdout(contains("used only by tests"));
    let config = with("test_only: true")
        + "  no_production_depends_on_test: {test_paths: ['src/verify/**']}\n";
    let project = Project::new(
        &config,
        &[
            ("src/cart.py", "def pay(): pass\n"),
            ("src/verify/cart.py", "from cart import pay\npay()\n"),
        ],
    );
    project
        .check()
        .code(1)
        .stdout(contains("used only by tests"));
}

#[test]
fn disconnecting_a_file_is_a_change_even_when_the_file_itself_stays_put() {
    let project = Project::new(
        "severity: error\nrules:\n  no_unreachable_files: {entry_files: [src/main.ts]}",
        &[
            ("src/main.ts", "import './part';"),
            ("src/part.ts", "export {};"),
        ],
    );
    project
        .run(&["rules", "--active"])
        .success()
        .stdout(contains("entry files: src/main.ts"));
    project.commit();
    project.write("src/main.ts", "export {};");
    project
        .check_change()
        .code(1)
        .stdout(contains("src/part.ts"));
    project
        .run(&["check", "--format", "sarif"])
        .code(1)
        .stdout(contains("no_unreachable_files"));
    project.run(&["baseline"]).success();
    project.check().success();
    project.write(
        "src/other.ts",
        "// archmonitor:ignore-file no_unreachable_files -- framework route\nexport {};",
    );
    project.check().success();
}

//! `weakened_tests` reports tests that check less after a change than before it. It
//! only warns, so no check here may fail because of it.

use assert_cmd::assert::Assert;
use assert_cmd::cargo::cargo_bin_cmd;
use predicates::prelude::*;
use predicates::str::contains;
use std::fs;
use std::process::Command;
use tempfile::TempDir;

const CONFIG: &str = "severity: error\nroots: [.]\nrules:\n  weakened_tests: true\n";
const PASSED: &str = "0 error(s), 0 warning(s)";

const CART: &str =
    "def total(prices):\n    return sum(prices)\n\n\ndef count(prices):\n    return len(prices)\n";
const CART_TESTS: &str = "from cart import count, total\n\n\ndef test_total():\n    assert total([1, 2]) == 3\n    assert total([]) == 0\n\n\ndef test_count():\n    assert count([1, 2]) == 2\n";

/// A repository whose branch `main` has these files, with a branch for the change.
struct Repository(TempDir);

impl Repository {
    fn with(files: &[(&str, &str)]) -> Self {
        let repository = Self(TempDir::new().unwrap());
        repository.git(&["init", "-q", "-b", "main"]);
        repository.write("archmonitor.yaml", CONFIG);
        for (file, text) in files {
            repository.write(file, text);
        }
        repository.git(&["add", "-A"]);
        repository.git(&["commit", "-q", "-m", "state"]);
        repository
    }

    fn with_cart() -> Self {
        Self::with(&[("cart.py", CART), ("test_cart.py", CART_TESTS)])
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn git(&self, args: &[&str]) {
        let identity = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let mut command = Command::new("git");
        let command = command.current_dir(self.0.path()).args(identity).args(args);
        let command = command.env_remove("GIT_DIR").env_remove("GIT_INDEX_FILE");
        let output = command.output().unwrap();
        let message = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "git {args:?}: {message}");
    }

    /// The strictest check there is.
    fn check(&self) -> Assert {
        let mut command = cargo_bin_cmd!("archmonitor");
        let command = command.current_dir(self.0.path());
        let strict = ["check", "--base", "main", "--fail-on", "warn"];
        command.args(strict).assert()
    }
}

/// What the check says when a test file changes from `before` to `after`.
fn check_change(file: &str, before: &str, after: &str) -> Assert {
    let repository = Repository::with(&[(file, before)]);
    repository.write(file, after);
    repository.check()
}

#[test]
fn a_skipped_and_a_deleted_test_are_reported() {
    let repository = Repository::with_cart();
    repository.write("cart.py", &CART.replace("sum(prices)", "3"));
    repository.write(
        "test_cart.py",
        "import pytest\nfrom cart import total\n\n\n@pytest.mark.skip\ndef test_total():\n    assert total([1, 2]) == 3\n    assert total([]) == 0\n",
    );
    repository
        .check()
        .success()
        .stdout(contains(
            "warn weakened_tests test_cart.py:6 test test_total ran before and is skipped now: @pytest.mark.skip\n",
        ))
        .stdout(contains(
            "weakened_tests test_cart.py test test_count is gone, and the code that it called is still there: count\n",
        ))
        .stdout(contains("  fix: Check whether the behavior was meant to change."));
}

#[test]
fn each_way_to_check_less_is_found() {
    let go = |body: &str| {
        format!("package cart\n\nimport \"testing\"\n\nfunc TestTotal(t *testing.T) {{\n{body}}}\n")
    };
    let go_check = "\tif got := Total(1, 2); got != 3 {\n\t\tt.Fatalf(\"got %d\", got)\n\t}\n";
    let java = |body: &str| {
        format!("class CartTest {{\n    @Test\n    void total() {{\n        {body}\n    }}\n}}\n")
    };
    let rust = |body: &str| format!("#[test]\nfn total() {{\n    {body}\n}}\n");
    let script = |body: &str| format!("it(\"adds\", () => {{\n  {body}\n}});\n");
    for (file, before, after, message) in [
        (
            "cart_test.go",
            go(go_check),
            go(&format!("\tt.Skip()\n{go_check}")),
            "test TestTotal ran before and is skipped now: t.Skip()",
        ),
        (
            "cart_test.go",
            go(go_check),
            go(&format!(
                "\tif os.Getenv(\"CI\") != \"\" {{\n\t\treturn\n\t}}\n{go_check}"
            )),
            "test TestTotal now stops early if os.Getenv(\"CI\")!=\"\"",
        ),
        (
            "src/CartTest.java",
            java("assertEquals(3, cart.total());"),
            java("cart.total();"),
            "test total no longer asserts anything; it had assertEquals(3,cart.total())",
        ),
        (
            "tests/cart.rs",
            rust("assert_eq!(total(&[1, 2]), 3);"),
            rust("assert!(total(&[1, 2]).is_some());"),
            "test total no longer compares a value; it had assert_eq!(total(&[1,2]),3)",
        ),
        (
            "cart.test.ts",
            script("expect(total([1, 2])).toBe(3);\n  expect(total([])).toBe(0);"),
            script("expect(total([1, 2])).toBe(3);"),
            "test adds has lost an assertion: expect(total([])).toBe(0)",
        ),
        (
            "test_cart.py",
            "def test_total():\n    assert total([1]) == 1\n    assert total([2]) == 2\n".into(),
            "def test_total():\n    assert total([1]) == 1\n    assert total([2]) == 2 or True\n"
                .into(),
            "test test_total has lost an assertion: assert total([2])==2",
        ),
        (
            "test_cart.py",
            "def test_total():\n    assert total([1]) == 1\n".into(),
            "pytestmark = pytest.mark.skip\ndef test_total():\n    assert total([1]) == 1\n".into(),
            "test test_total ran before and is skipped now: the suite around it is skipped",
        ),
        (
            "cart.test.js",
            script("expect(total([1, 2])).toBe(3);"),
            script("total([1, 2]);\n  expect(true).toBe(true);"),
            "test adds cannot fail, because it only has expect(true).toBe(true)",
        ),
    ] {
        let assert = check_change(file, &before, &after).success();
        assert.stdout(contains(message));
    }
}

#[test]
fn a_change_that_checks_as_much_passes() {
    let moved = CART_TESTS.replace("def test_count", "def test_number_of_prices");
    let stricter = CART_TESTS.replace("== 3\n", "== 3\n    assert total([5]) == 5\n");
    let other_value = CART_TESTS.replace("total([1, 2]) == 3", "total([1, 2]) == 4");
    for tests in [moved, stricter, other_value] {
        let repository = Repository::with_cart();
        repository.write("test_cart.py", &tests);
        repository.check().success().stdout(contains(PASSED));
    }

    let repository = Repository::with_cart();
    repository.git(&["mv", "test_cart.py", "test_prices.py"]);
    repository.check().success().stdout(contains(PASSED));
}

/// One tree cannot pass or fail this rule, so `docs-site/examples` has none for it, and
/// `language_checks` leaves it out. This covers each language instead.
#[test]
fn each_language_reports_a_skipped_test() {
    for (file, test, skipped) in [
        (
            "cart_test.py",
            "def test_adds():\n    assert total(1) == 3\n",
            "@pytest.mark.skip\n",
        ),
        (
            "cart.test.ts",
            "('adds', () => { expect(total(1)).toBe(3); });\n",
            "it.skip",
        ),
        (
            "cart.test.js",
            "('adds', () => { expect(total(1)).toBe(3); });\n",
            "xit",
        ),
        (
            "tests/cart.rs",
            "#[test]\nfn adds() { assert_eq!(total(1), 3); }\n",
            "#[ignore]\n",
        ),
        (
            "CartTest.java",
            "class CartTest { @Test void adds() { assertEquals(3, total(1)); } }\n",
            "@Disabled ",
        ),
        (
            "CartTest.kt",
            "class CartTest { @Test fun adds() { assertEquals(3, total(1)) } }\n",
            "@Ignore ",
        ),
        (
            "CartTests.cs",
            "class CartTests { [Test] public void Adds() { Assert.AreEqual(3, Total(1)); } }\n",
            "[Ignore(\"x\")] ",
        ),
        (
            "cart_test.go",
            "package cart\nfunc TestAdds(t *testing.T) { if total(1) != 3 { t.Fatal(\"x\") } }\n",
            "t.Skip(); ",
        ),
        (
            "cart_test.cpp",
            "TEST(Cart, Adds) { EXPECT_EQ(total(1), 3); }\n",
            "GTEST_SKIP(); ",
        ),
        (
            "test_cart.c",
            "void test_adds(void) { TEST_ASSERT_EQUAL(3, total(1)); }\n",
            "TEST_IGNORE(); ",
        ),
    ] {
        // Where the mark belongs: before the test, in place of `it`, or first in its body.
        let place = [
            "@Test",
            "[Test]",
            "('adds'",
            "if total",
            "EXPECT",
            "TEST_ASSERT",
            "def ",
            "fn ",
        ];
        let place = place.iter().find_map(|it| test.find(it)).unwrap();
        let with = |mark: &str| format!("{}{mark}{}", &test[..place], &test[place..]);
        let plain = if test.starts_with('(') { "it" } else { "" };
        let message = contains(format!("weakened_tests {file}")).and(contains("is skipped now"));
        let changed = check_change(file, &with(plain), &with(skipped));
        changed.success().stdout(message);
        let same = check_change(file, &with(plain), &format!("{}\n", with(plain)));
        same.success().stdout(contains(PASSED));
    }
}

/// The feature goes away together with its test.
#[test]
fn a_test_of_removed_code_may_go() {
    let repository = Repository::with_cart();
    repository.write("cart.py", CART.split("\n\n\ndef count").next().unwrap());
    let tests = CART_TESTS.split("\n\n\ndef test_count").next().unwrap();
    repository.write("test_cart.py", tests);
    repository.check().success().stdout(contains(PASSED));
}

#[test]
fn the_change_cannot_hide_it() {
    let skipped = CART_TESTS.replace("def test_total", "@pytest.mark.skip\ndef test_total");

    let repository = Repository::with_cart();
    let comment = "# archmonitor:ignore weakened_tests -- flaky\n@pytest.mark.skip";
    let accepted = skipped.replace("@pytest.mark.skip", comment);
    repository.write("test_cart.py", &accepted);
    let hidden = contains("is skipped now: @pytest.mark.skip; a new comment accepts it");
    repository.check().success().stdout(hidden);

    for config in [
        CONFIG.replace("weakened_tests: true", "weakened_tests: false"),
        format!("{CONFIG}exclude: ['test_*.py']\n"),
    ] {
        let repository = Repository::with_cart();
        repository.write("test_cart.py", &skipped);
        repository.write("archmonitor.yaml", &config);
        let loosened = contains("weakened_tests test_cart.py").and(contains("the changed config"));
        repository.check().success().stdout(loosened);
    }
}

/// Wrong findings of this rule are too common for it to stop a change.
#[test]
fn it_never_fails_a_check() {
    let skipped = CART_TESTS.replace("def test_total", "@pytest.mark.skip\ndef test_total");
    let repository = Repository::with_cart();
    repository.write("test_cart.py", &skipped);
    let warned = contains("warn weakened_tests").and(contains("0 error(s), 1 warning(s)"));
    repository.check().success().stdout(warned);

    let limit =
        "severity: warn\nroots: [.]\nrules:\n  weakened_tests: true\n  max_lines_per_file: 9\n";
    repository.write("archmonitor.yaml", limit);
    repository.write("long.py", &"x = 1\n".repeat(10));
    let other = contains("warn weakened_tests").and(contains("warn max_lines_per_file long.py"));
    repository.check().code(1).stdout(other);

    let error = CONFIG.replace("true\n", "{ severity: error }\n");
    repository.write("archmonitor.yaml", &error);
    let message = "rules.weakened_tests.severity cannot be 'error', because this rule only warns";
    repository.check().code(2).stderr(contains(message));
}

#[test]
fn without_a_base_the_check_says_that_it_compares_nothing() {
    let repository = Repository::with_cart();
    let mut command = cargo_bin_cmd!("archmonitor");
    let command = command.current_dir(repository.0.path()).arg("check");
    let note = "weakened_tests compares two versions, so it checks nothing without --base";
    let output = command.assert().success().get_output().clone();
    let text = [output.stdout, output.stderr].concat();
    assert!(String::from_utf8_lossy(&text).contains(note));
}

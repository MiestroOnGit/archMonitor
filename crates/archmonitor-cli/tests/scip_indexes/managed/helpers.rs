//! Callee sites from scip-typescript 0.6.2, including two calls spelled alike.

use super::super::{
    commit, definition, index, index::token, shop, use_of, Document, Project, PASSED,
};
use super::comparison::compare;
use predicates::{prelude::*, str::contains};

const CART: &str = "scip-typescript npm shop 1.0.0 src/tests/`cart.ts`/verify().";
const ORDER: &str = "scip-typescript npm shop 1.0.0 src/tests/`order.ts`/verify().";
const TESTS: &str = "import * as cart from './tests/cart';
import * as order from './tests/order';
import { verify as checkCart } from './tests/cart';
it('cart', () => { cart.verify(3); });
it('order', () => { order.verify(5); });
it('both', () => { cart.verify(3); order.verify(5); });
it('alias', () => { checkCart(3); });
";

fn project() -> Project {
    let p = Project::managed();
    p.write(
        "archmonitor.yaml",
        b"roots: [src]\nrules: {weakened_tests: true}\n",
    );
    p.write("src/cart.test.ts", TESTS.as_bytes());
    p.write(
        "src/tests/cart.ts",
        b"export function verify(value: number) { expect(value).toBe(3); }\n",
    );
    p.write(
        "src/tests/order.ts",
        b"export function verify(value: number) { expect(value).toBe(5); }\n",
    );
    sample(&p, &[definition(0, 16, CART)]);
    commit(&p);
    p
}

fn sample(p: &Project, cart: &[Vec<u8>]) {
    let tests = Document::new(
        "src/cart.test.ts",
        &[
            use_of(2, 9, CART),
            token(2, 19, 28, CART, false),
            use_of(3, 24, CART),
            use_of(4, 26, ORDER),
            use_of(5, 24, CART),
            use_of(5, 41, ORDER),
            token(6, 20, 29, CART, false),
        ],
    );
    let cart = Document::new("src/tests/cart.ts", cart);
    let order = Document::new("src/tests/order.ts", &[definition(0, 16, ORDER)]);
    p.write(
        "sample",
        &index("file:///code", &[shop(), cart, order, tests]),
    );
}

#[test]
fn losing_the_last_assertion_only_weakens_tests_that_rely_on_that_helper() {
    let p = project();
    let export = p.1.path().join("base");
    p.command("index")
        .arg("--export")
        .arg(&export)
        .assert()
        .success();
    compare(&p, Some(&export))
        .success()
        .stdout(contains(PASSED));

    // The declaration and call spans stay put. Only the helper body changes.
    p.write(
        "src/tests/cart.ts",
        b"export function verify(value: number) {}\n",
    );
    compare(&p, Some(&export))
        .success()
        .stdout(contains("test cart no longer asserts anything"))
        .stdout(contains("test alias no longer asserts anything"))
        .stdout(contains(
            "test verify has lost an assertion: expect(value).toBe(3)",
        ))
        .stdout(contains("0 error(s), 3 warning(s)"))
        .stdout(contains("test order ").not())
        .stdout(contains("test both ").not());
    assert_eq!(p.calls(), 2);
}

#[test]
fn without_indexes_the_helper_name_still_looks_like_an_assertion() {
    let p = project();
    p.write(
        "src/tests/cart.ts",
        b"export function verify(value: number) {}\n",
    );
    compare(&p, None).success().stdout(contains(PASSED));
    assert_eq!(p.calls(), 0);
}

#[test]
fn a_helper_that_forwards_to_an_assertion_is_not_empty() {
    let p = project();
    p.build_index();
    p.write(
        "src/tests/cart.ts",
        b"export function verify(value: number) { order.verify(value); }\nimport * as order from './order';\n",
    );
    sample(&p, &[definition(0, 16, CART), use_of(0, 46, ORDER)]);
    compare(&p, None).success().stdout(contains(PASSED));
    assert_eq!(p.calls(), 2);
}

#[test]
fn current_coverage_alone_cannot_verify_a_project_helper_in_both_revisions() {
    let p = project();
    p.write(
        "src/tests/cart.ts",
        b"export function verify(value: number) {}\n",
    );
    p.build_index();
    super::comparison::compare_command(&p, None)
        .args(["--require-scip-links", "--fail-on", "never"])
        .assert()
        .code(2)
        .stderr(contains("missing comparison evidence"));
    compare(&p, None).success().stdout(contains(PASSED));
}

#[test]
fn a_statement_without_a_test_word_is_still_the_linked_helper_body() {
    let p = project();
    p.build_index();
    p.write(
        "src/tests/cart.ts",
        b"export function verify(value: number) { void value; }\n",
    );
    compare(&p, None)
        .success()
        .stdout(contains("test cart no longer asserts anything"))
        .stdout(contains("test alias no longer asserts anything"))
        .stdout(contains("test verify has lost an assertion"))
        .stdout(contains("0 error(s), 3 warning(s)"))
        .stdout(contains("test order ").not())
        .stdout(contains("test both ").not());
}

#[test]
fn typescript_tests_follow_javascript_helpers_in_the_same_index() {
    let p = Project::managed();
    p.write(
        "archmonitor.yaml",
        b"roots: [src]\nrules: {weakened_tests: true}\n",
    );
    let name = "scip-typescript npm shop 1.0.0 src/tests/`cart.js`/verify().";
    p.write(
        "src/cart.test.ts",
        b"import {verify} from './tests/cart';\nit('cart', () => { verify(3); });\n",
    );
    let tests = Document::new(
        "src/cart.test.ts",
        &[use_of(0, 8, name), use_of(1, 19, name)],
    );
    let path = "src/tests/cart.js";
    p.write(
        path,
        b"export function verify(value) { expect(value).toBe(3); }\n",
    );
    let cart = Document::new(path, &[definition(0, 16, name)]);
    p.write("sample", &index("file:///code", &[shop(), cart, tests]));
    commit(&p);
    p.build_index();
    p.write(path, b"export function verify(value) { void value; }\n");
    compare(&p, None)
        .success()
        .stdout(contains("test cart no longer asserts anything"))
        .stdout(contains("test verify has lost an assertion"));
}

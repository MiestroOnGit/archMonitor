//! A test may only identify its target in an index.
use super::{
    definition, index, only_cart, shop, use_of, Document, Project, CART_TOTAL, ORDER_TOTAL, PASSED,
    RULE, WITH_INDEX,
};
use predicates::{prelude::*, str::contains};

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
fn only_a_confirmed_test_use_can_distinguish_the_two_methods() {
    let config = RULE.replace("no_unused_code: true", "no_unused_code: {test_only: true}");
    let p = Project::new(&format!("{config}{WITH_INDEX}"));
    p.write(
        "src/shop.js",
        b"class Cart { total() {} }\nclass Order { total() {} }\n",
    );
    p.write("src/shop.test.js", b"value.total();\n");
    p.check(&[]).success().stdout(contains("is ambiguous"));
    let defs = Document::new(
        "src/shop.js",
        &[
            definition(0, 13, CART_TOTAL),
            definition(1, 14, ORDER_TOTAL),
        ],
    );
    let test = Document::new("src/shop.test.js", &[use_of(0, 6, CART_TOTAL)]);
    p.write("build/index.scip", &index("file:///code", &[defs, test]));
    p.check(&[]).code(1).stdout(
        contains("Cart.total is used only by tests").and(contains("Order.total is never used")),
    );
    p.write("src/main.js", b"value.total();\n");
    p.check(&[]).success();
}

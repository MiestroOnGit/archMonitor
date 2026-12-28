//! What marks a function as a test, and what keeps a test from running.

use super::assertions::{asserts_inside, callee_text, CALL_KINDS};
use super::names::last_name;
use super::{compact, shortened, Scope, TestStyle};
use crate::ts::node_text;
use archmonitor_plugin_api::{AssertionFact, Strength};
use tree_sitter::Node;

/// Attributes of a test, by the last part of their name.
const TESTS: &[&str] = &[
    "DataTestMethod",
    "ParameterizedTest",
    "RepeatedTest",
    "Test",
    "TestCase",
    "TestCaseSource",
    "TestFactory",
    "TestMethod",
    "TestTemplate",
    "rstest",
    "test",
    "test_case",
    "wasm_bindgen_test",
];

/// Attributes and decorators that always skip.
pub(super) const SKIPS: &[&str] = &[
    "Disabled",
    "Ignore",
    "expectedFailure",
    "ignore",
    "skip",
    "xfail",
];

/// Attributes and decorators that skip under a condition.
const CONDITIONS: &[&str] = &[
    "DisabledIf",
    "DisabledOn",
    "EnabledIf",
    "EnabledOn",
    "skipIf",
    "skipUnless",
    "skipif",
];

const CASES: &[&str] = &["fit", "it", "specify", "test", "xit", "xtest"];
const SUITES: &[&str] = &["context", "describe", "fdescribe", "suite", "xdescribe"];

/// Macros that stand for the head of a test function.
const MACROS: &[&str] = &[
    "BOOST_AUTO_TEST_CASE",
    "BOOST_FIXTURE_TEST_CASE",
    "TEST",
    "TEST_F",
    "TEST_P",
    "TYPED_TEST",
    "TYPED_TEST_P",
];

/// Macros before a block of statements, as Catch2 and doctest have them.
const CASE_MACROS: &[&str] = &[
    "SCENARIO",
    "TEST_CASE",
    "TEST_CASE_METHOD",
    "TEST_CASE_TEMPLATE",
];

/// Attributes that say how a test has to fail.
const EXPECTATIONS: &[&str] = &["should_panic", "ExpectedException", "(expected="];

/// What a call that skips is called on, because `rows.skip(1)` skips no test.
const RUNNERS: &[&str] = &[
    "Assert", "b", "context", "ctx", "it", "pytest", "self", "t", "tb", "test", "this", "unittest",
];

#[derive(Default)]
pub(super) struct Marks {
    pub(super) is_test: bool,
    /// Whether this is the callback of `describe`.
    pub(super) is_suite: bool,
    /// The label or the macro arguments, if the function has no name of its own.
    pub(super) name: Option<String>,
    pub(super) skipped: Option<String>,
    pub(super) stops_when: Vec<String>,
    /// What an attribute asserts, such as `#[should_panic]`.
    pub(super) expects: Option<AssertionFact>,
}

impl Marks {
    pub(super) fn of(node: Node<'_>, source: &str, style: TestStyle, is_function: bool) -> Self {
        let mut marks = Self::default();
        if !is_function && !is_declaration(node.kind()) {
            return marks;
        }
        match style {
            TestStyle::Attribute => marks.read_attributes(node, source, is_function),
            TestStyle::Name(prefix) => {
                let name = node.child_by_field_name("name");
                let named = name.is_some_and(|name| node_text(name, source).starts_with(prefix));
                marks.is_test = is_function && named;
                marks.read_attributes(node, source, false);
            }
            TestStyle::Call if is_function => marks.read_call_around(node, source),
            TestStyle::Macro if is_function => marks.read_macro(node, source),
            TestStyle::Call | TestStyle::Macro => {}
        }
        marks
    }

    fn read_attributes(&mut self, node: Node<'_>, source: &str, is_function: bool) {
        for text in attributes(node, source) {
            let name = attribute_name(&text);
            let is_named = |names: &[&str]| names.contains(&name);
            if is_function
                && (is_named(TESTS) || name.ends_with("Fact") || name.ends_with("Theory"))
            {
                self.is_test = true;
            }
            if EXPECTATIONS.iter().any(|part| text.contains(part)) {
                self.expects = Some(AssertionFact {
                    line: node.start_position().row as u32 + 1,
                    text: shortened(text.clone()),
                    strength: Strength::Value,
                });
            }
            if CONDITIONS.iter().any(|start| name.starts_with(start))
                || is_conditional_ignore(&text)
            {
                self.stops_when.push(shortened(text));
            } else if is_named(SKIPS) || text.contains("Skip=") || text.contains("enabled=false") {
                self.skipped.get_or_insert(shortened(text));
            }
        }
    }

    /// Read `it.skip("adds", …)` around a callback.
    fn read_call_around(&mut self, function: Node<'_>, source: &str) {
        let arguments = function.parent().filter(|it| it.kind() == "arguments");
        let Some(call) = arguments.and_then(|it| it.parent()) else {
            return;
        };
        let callee = callee_text(call, source);
        let parts: Vec<&str> = callee.split(['.', '(']).collect();
        let first = parts[0];
        self.is_test = CASES.contains(&first);
        self.is_suite = SUITES.contains(&first) || self.is_test && parts.contains(&"describe");
        self.is_test &= !self.is_suite;
        if !self.is_test && !self.is_suite {
            return;
        }
        let label = arguments
            .and_then(|it| it.named_child(0))
            .filter(|it| it.id() != function.id());
        let label = label.map(|label| compact(node_text(label, source)));
        self.name = Some(label.map_or_else(String::new, |label| {
            label.trim_matches(['"', '\'', '`']).into()
        }));
        let options = arguments
            .map(|it| compact(node_text(it, source)))
            .unwrap_or_default();
        let head = &options[..options
            .find("=>")
            .or(options.find("function"))
            .unwrap_or(options.len())];
        let is_off = parts
            .iter()
            .any(|part| matches!(*part, "skip" | "todo" | "fixme"));
        if is_off || first.starts_with('x') || head.contains("skip:true") {
            self.skipped = Some(callee.clone());
        } else if parts.iter().any(|part| matches!(*part, "skipIf" | "runIf")) {
            self.stops_when.push(shortened(callee.clone()));
        }
    }

    /// Read `TEST(Suite, Name)`. In C, a test is a function that is named like one.
    fn read_macro(&mut self, function: Node<'_>, source: &str) {
        let Some(head) = function
            .child_by_field_name("declarator")
            .or_else(|| case_head(function))
        else {
            return;
        };
        let text = compact(node_text(head, source));
        let (name, arguments) = text.split_once('(').unwrap_or((&text, ""));
        if !MACROS.contains(&name) && !CASE_MACROS.contains(&name) {
            let name = name.trim_start_matches('*');
            self.is_test = name.starts_with("test_") || name.ends_with("_test");
            return;
        }
        self.is_test = true;
        let label = arguments
            .trim_end_matches([')', ';'])
            .replace(',', ".")
            .replace('"', "");
        // Catch2 leaves out what has a tag that starts with a dot.
        if label.contains("DISABLED_") || label.contains("[.") || label.contains("[!mayfail]") {
            self.skipped = Some(format!("{name}({arguments}"));
        }
        self.name = Some(label.replace("DISABLED_", ""));
    }

    /// The scope, without what only says whether a suite runs.
    pub(super) fn scope(&self, scope: &Scope) -> Option<String> {
        let mut path = scope.path()?;
        for (mark, plain) in [
            (".skip(", "("),
            (".only(", "("),
            ("xdescribe(", "describe("),
            ("fdescribe(", "describe("),
        ] {
            path = path.replace(mark, plain);
        }
        Some(path)
    }
}

/// Whether attributes can stand before it. To look for them at every node takes longer than
/// all the rest, because the tree finds a parent or a neighbor by a search from its root.
fn is_declaration(kind: &str) -> bool {
    ["_declaration", "_definition", "_item"]
        .iter()
        .any(|end| kind.ends_with(end))
}

/// The attributes, annotations, or decorators of a declaration, without spaces.
fn attributes(node: Node<'_>, source: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut add = |node: Node<'_>| found.push(compact(node_text(node, source)));
    // Rust puts them before the item, among its comments.
    let mut before = node.prev_sibling();
    while let Some(item) = before.filter(|it| it.is_extra() || it.kind() == "attribute_item") {
        if item.kind() == "attribute_item" {
            add(item);
        }
        before = item.prev_sibling();
    }
    let decorated = node
        .parent()
        .filter(|it| it.kind() == "decorated_definition");
    let holders = [
        Some(node),
        node.child_by_field_name("modifiers"),
        decorated,
        modifiers(node),
    ];
    for holder in holders.into_iter().flatten() {
        let mut cursor = holder.walk();
        let is_attribute = |kind: &str| {
            matches!(
                kind,
                "annotation" | "attribute_list" | "decorator" | "marker_annotation"
            )
        };
        holder
            .children(&mut cursor)
            .filter(|it| is_attribute(it.kind()))
            .for_each(&mut add);
    }
    found
}

/// `TEST_CASE("adds")` before its block.
fn case_head(block: Node<'_>) -> Option<Node<'_>> {
    let before = block
        .prev_named_sibling()
        .filter(|_| block.kind() == "compound_statement")?;
    before
        .named_child(0)
        .filter(|it| it.kind() == "call_expression")
}

pub(super) fn is_case(block: Node<'_>, source: &str) -> bool {
    case_head(block).is_some_and(|head| CASE_MACROS.contains(&callee_text(head, source).as_str()))
}

fn modifiers(node: Node<'_>) -> Option<Node<'_>> {
    let mut cursor = node.walk();
    let found = node
        .children(&mut cursor)
        .find(|it| it.kind() == "modifiers");
    found
}

/// `skip` of `@pytest.mark.skip(reason="…")`, and `test` of `#[tokio::test]`.
fn attribute_name(text: &str) -> &str {
    let text = text.trim_start_matches(['#', '!', '[', '@']);
    let end = text.find(['(', ']', '=', ',']).unwrap_or(text.len());
    let name = &text[..end];
    name.rsplit(['.', ':']).next().unwrap_or(name)
}

/// `#[cfg_attr(windows, ignore)]`
fn is_conditional_ignore(text: &str) -> bool {
    text.starts_with("#[cfg_attr(") && text.contains(",ignore")
}

/// Whether this declares a test, as `it.skip("adds", () => …)` does.
pub(super) fn takes_function(call: Node<'_>) -> bool {
    let arguments = call.child_by_field_name("arguments");
    arguments.is_some_and(|arguments| {
        let mut cursor = arguments.walk();
        let found = arguments
            .named_children(&mut cursor)
            .any(|it| it.kind().contains("function"));
        found
    })
}

pub(super) fn is_skip_call(callee: &str) -> bool {
    let skips = |name: &str| {
        matches!(
            name,
            "Ignore"
                | "Inconclusive"
                | "Skip"
                | "SkipNow"
                | "Skipf"
                | "fixme"
                | "skip"
                | "skipTest"
                | "xfail"
        )
    };
    match callee.rsplit_once('.') {
        Some((runner, name)) => skips(name) && RUNNERS.contains(&runner),
        None => matches!(callee, "GTEST_SKIP" | "TEST_IGNORE" | "pending"),
    }
}

/// Whether the function around `block` always gets to this call.
pub(super) fn is_unconditional(call: Node<'_>, block: Node<'_>) -> bool {
    let mut around = call.parent();
    while let Some(node) = around.filter(|node| node.id() != block.id()) {
        let kind = node.kind();
        let branches = [
            "if", "for", "while", "match", "switch", "case", "catch", "except", "lambda",
            "function", "closure",
        ];
        if branches.iter().any(|word| kind.contains(word)) || kind == "func_literal" {
            return false;
        }
        around = node.parent();
    }
    // `test.skip(isWindows, "…")` of Playwright names its condition.
    let arguments = call.child_by_field_name("arguments");
    let first = arguments.and_then(|it| it.named_child(0));
    first.is_none_or(|it| {
        it.kind().contains("string") || arguments.is_some_and(|it| it.named_child_count() == 1)
    })
}

/// The condition of an `if` right in the test that ends it without an assertion.
pub(super) fn stops_when(node: Node<'_>, block: Node<'_>, source: &str) -> Option<String> {
    if !matches!(node.kind(), "if_statement" | "if_expression") {
        return None;
    }
    let holds = |around: Node<'_>| around.id() == block.id();
    let parent = node.parent()?;
    if !holds(parent) && !parent.parent().is_some_and(holds) {
        return None;
    }
    // Kotlin names no field for it, and Go puts a list into the block.
    let body = node
        .child_by_field_name("consequence")
        .or_else(|| node.named_child(1))?;
    let list = body
        .named_child(0)
        .filter(|it| it.kind() == "statement_list");
    let body = list.unwrap_or(body);
    let count = body.named_child_count();
    let last = if body.kind().contains("return") {
        body
    } else {
        body.named_child(count.checked_sub(1)? as u32)?
    };
    let ends = last.kind().contains("return")
        || node_text(last, source).starts_with("return")
        || is_skip(last, source);
    if !ends || asserts_inside(body, source) {
        return None;
    }
    let condition = node.child_by_field_name("condition")?;
    Some(compact(node_text(condition, source)))
}

fn is_skip(statement: Node<'_>, source: &str) -> bool {
    let call = if CALL_KINDS.contains(&statement.kind()) {
        Some(statement)
    } else {
        statement
            .named_child(0)
            .filter(|it| CALL_KINDS.contains(&it.kind()))
    };
    call.is_some_and(|call| {
        let callee = callee_text(call, source);
        is_skip_call(&callee) || last_name(&callee) == Some("skipTest")
    })
}

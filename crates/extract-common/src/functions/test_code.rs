//! The tests of a file, and the helpers that they call.

mod assertions;
mod calls;
pub(super) use calls::declaration;
mod lost;
mod marks;
mod names;
mod python;
mod strength;

use super::scope::Scope;
use super::{function_body, kind_in, FunctionSyntax};
use crate::ts::node_text;
use archmonitor_plugin_api::{AssertionFact, SourceFile, Strength, TestFact};
use assertions::{assertion_at, callee_text, CALL_KINDS};
use marks::Marks;
use tree_sitter::{Node, Tree};

/// How a language says that a function is a test.
#[derive(Clone, Copy, Debug)]
pub enum TestStyle {
    /// `#[test]`, `@Test`, or `[Fact]` before the function.
    Attribute,
    /// The name of the function, as in `def test_total` and `func TestTotal`.
    Name(&'static str),
    /// A call that takes the function, as in `it("adds", () => …)`.
    Call,
    /// A macro in place of the name, as in `TEST(Suite, Name)`.
    Macro,
}

/// The longest text of an assertion or a condition that a fact holds.
const MAX_TEXT: usize = 400;

/// Collect the functions of test code. A file without a word of testing in it is not
/// walked, which keeps this cheap for production code.
pub fn extract_tests(
    file: &SourceFile,
    tree: &Tree,
    syntax: &FunctionSyntax,
    style: TestStyle,
) -> Vec<TestFact> {
    if !mentions_tests(file, style) {
        return Vec::new();
    }
    read(file, tree, syntax, style)
}

/// A direct call under test_paths can identify a helper even after its last
/// assertion disappears. A parse failure is not proof of an empty body.
pub fn helper_bodies(
    file: &SourceFile,
    grammar: tree_sitter::Language,
    syntax: &FunctionSyntax,
    style: TestStyle,
) -> Option<Vec<TestFact>> {
    let tree = crate::parse_source(grammar, &file.contents).ok()?;
    (!tree.root_node().has_error()).then(|| read(file, &tree, syntax, style))
}

fn read(
    file: &SourceFile,
    tree: &Tree,
    syntax: &FunctionSyntax,
    style: TestStyle,
) -> Vec<TestFact> {
    let reader = Reader {
        file,
        source: &file.contents,
        syntax,
        style,
    };
    let mut tests = Vec::new();
    reader.visit(tree.root_node(), &Scope::default(), false, &mut tests);
    if matches!(style, TestStyle::Name(_)) {
        python::drop_replaced(&mut tests);
    }
    tests
}

/// Whether the file has a word of testing in it.
pub fn mentions_tests(file: &SourceFile, style: TestStyle) -> bool {
    let has = |words: &[&str]| words.iter().any(|word| file.contents.contains(word));
    match style {
        TestStyle::Attribute => has(&["test]", "test(", "Test", "Fact", "Theory", "rstest"]),
        TestStyle::Name(prefix) => has(&[prefix]) || has(&["assert"]),
        TestStyle::Call => has(&["it(", "test(", "it.", "test.", "expect("]),
        TestStyle::Macro => has(&["TEST", "test_", "assert"]),
    }
}

struct Reader<'a> {
    file: &'a SourceFile,
    source: &'a str,
    syntax: &'a FunctionSyntax,
    style: TestStyle,
}

impl Reader<'_> {
    fn visit(&self, node: Node<'_>, scope: &Scope, skipped: bool, out: &mut Vec<TestFact>) {
        let is_function = self.block_of(node).is_some();
        let marks = self.marks(node, is_function);
        let skipped_here = skipped
            || marks.skipped.is_some()
            || matches!(self.style, TestStyle::Name(_)) && python::skips_all(node, self.source);
        // A callback inside a test is a part of that test.
        if is_function && !marks.is_suite && (marks.is_test || !scope.in_function) {
            out.push(self.fact(node, scope, &marks, skipped));
        }
        let inner = match &marks.name {
            Some(label) if marks.is_suite => Some(scope.with(label)),
            _ => scope.inside(node, self.source, is_function),
        };
        let scope = inner.as_ref().unwrap_or(scope);
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.visit(child, scope, skipped_here, out);
        }
    }

    /// The body of a function, or the block of a test case that has no function.
    fn block_of<'a>(&self, node: Node<'a>) -> Option<Node<'a>> {
        if kind_in(node.kind(), self.syntax.function_kinds) {
            return function_body(node);
        }
        let is_case = matches!(self.style, TestStyle::Macro) && marks::is_case(node, self.source);
        is_case.then_some(node)
    }

    fn marks(&self, node: Node<'_>, is_function: bool) -> Marks {
        Marks::of(node, self.source, self.style, is_function)
    }

    fn fact(&self, node: Node<'_>, scope: &Scope, marks: &Marks, skipped: bool) -> TestFact {
        let mut body = Body {
            assertions: marks.expects.clone().into_iter().collect(),
            ..Body::default()
        };
        if let Some(block) = self.block_of(node) {
            self.read_body(block, block, false, &mut body);
        }
        body.calls.sort_unstable();
        body.calls.dedup();
        let around = skipped.then(|| "the suite around it is skipped".to_string());
        let name = marks.name.clone().filter(|_| marks.is_test);
        let mut fact = TestFact {
            name: name.unwrap_or_else(|| super::function_name(node, self.source)),
            scope: marks.scope(scope),
            file: self.file.relative_path.clone(),
            line: node.start_position().row as u32 + 1,
            is_test: marks.is_test,
            skipped: marks.skipped.clone().or(body.skipped).or(around),
            stops_when: marks
                .stops_when
                .iter()
                .cloned()
                .chain(body.stops_when)
                .collect(),
            assertions: body.assertions,
            calls: body.calls,
            declaration: declaration(node, self.file).map(|(range, _)| range),
            call_sites: Vec::new(),
        };
        for call in body.sites {
            fact.add_call_site(call.name, call.bytes, call.assertion, call.on_self);
        }
        fact
    }

    /// Read what the function around `block` does. A test inside it has a fact of its own.
    /// What is `lost` is never run, or nobody sees it fail.
    fn read_body(&self, node: Node<'_>, block: Node<'_>, lost: bool, body: &mut Body) {
        let is_function = kind_in(node.kind(), self.syntax.function_kinds);
        if is_function && node != block && self.marks(node, true).is_test {
            return;
        }
        if let Some((outermost, mut assertion)) = assertion_at(node, self.source) {
            if lost {
                assertion.strength = Strength::Constant;
            } else {
                calls::possible_helper(node, self.source, body);
                // Its arguments call the code under test.
                self.read_calls(outermost, body);
            }
            body.assertions.push(assertion);
            return;
        }
        if kind_in(node.kind(), CALL_KINDS) {
            if !lost {
                self.read_call(node, block, body);
            }
        } else if let Some(name) = assertions::created_type(node, self.source).filter(|_| !lost) {
            body.calls.push(name.to_string());
        } else if let Some(condition) = marks::stops_when(node, block, self.source) {
            body.stops_when.push(shortened(condition));
        }
        let mut cursor = node.walk();
        let mut ended = lost;
        for child in node.children(&mut cursor) {
            let is_lost = ended || lost::is_lost(node, child, self.source);
            self.read_body(child, block, is_lost, body);
            ended |= lost::leaves(child);
        }
    }

    fn read_call(&self, call: Node<'_>, block: Node<'_>, body: &mut Body) {
        let callee = callee_text(call, self.source);
        if marks::is_skip_call(&callee) && !marks::takes_function(call) {
            if marks::is_unconditional(call, block) {
                let text = shortened(compact(node_text(call, self.source)));
                body.skipped.get_or_insert(text);
            }
            return;
        }
        calls::record(call, self.source, &callee, body, None);
    }

    fn read_calls(&self, node: Node<'_>, body: &mut Body) {
        if kind_in(node.kind(), CALL_KINDS) {
            let callee = callee_text(node, self.source);
            if !assertions::chain_asserts(node, self.source) {
                calls::record(node, self.source, &callee, body, None);
            }
        }
        let created = assertions::created_type(node, self.source);
        body.calls.extend(created.map(str::to_string));
        if node.kind() == "identifier" {
            calls::macro_argument(node, self.source, body);
        }
        if node.kind() == "macro_invocation" {
            // The arguments of a Rust macro are loose tokens.
            body.calls
                .extend(calls_in_tokens(node_text(node, self.source)));
        }
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.read_calls(child, body);
        }
    }
}

/// The names before an opening parenthesis.
fn calls_in_tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    text.match_indices('(').filter_map(move |(at, _)| {
        let start = text[..at].trim_end_matches(is_word).len();
        (start < at).then(|| text[start..at].to_string())
    })
}

#[derive(Default)]
struct Body {
    skipped: Option<String>,
    stops_when: Vec<String>,
    assertions: Vec<AssertionFact>,
    calls: Vec<String>,
    sites: Vec<calls::Occurrence>,
}

/// The text without spaces outside of words, so that formatting does not matter.
fn compact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    for part in text.split_whitespace() {
        let joins_words = out.ends_with(is_word) && part.starts_with(is_word);
        if joins_words {
            out.push(' ');
        }
        out.push_str(part);
    }
    out
}

fn shortened(mut text: String) -> String {
    if text.len() > MAX_TEXT {
        let end = (0..=MAX_TEXT).rev().find(|at| text.is_char_boundary(*at));
        text.truncate(end.unwrap_or(0));
        text.push('…');
    }
    text
}

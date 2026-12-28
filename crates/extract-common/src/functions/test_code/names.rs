//! The names of the functions that assert, in the libraries of all languages.

/// Libraries whose functions all assert, as in `assert.Equal` and `require.NoError`.
pub(super) const LIBRARIES: &[&str] = &["assert", "require", "assertions"];

/// Names that assert without the word in them.
const NAMES: &[&str] = &[
    "coverify",
    "expecttypeof",
    "raises",
    "should",
    "verify",
    "verifyall",
    "verifynomoreinteractions",
    "verifynoothercalls",
    "warns",
];

/// First words of the macros of C and C++ libraries.
const MACROS: &[&str] = &["EXPECT_", "ASSERT_", "CHECK", "REQUIRE", "BOOST_"];

/// Calls that fail a test. Their condition is that of the `if` around them.
const FAILURES: &[&str] = &[
    "Error", "Errorf", "Fail", "FailNow", "Fatal", "Fatalf", "fail",
];

/// What a call that fails a test is called on, because `fmt.Errorf` fails none.
pub(super) const RUNNERS: &[&str] = &[
    "Assert",
    "Assertions",
    "b",
    "f",
    "s",
    "self",
    "t",
    "tb",
    "this",
];

/// Whether a call of `callee` asserts, given as written.
pub(super) fn asserts(callee: &str) -> bool {
    let callee = without_type_arguments(callee);
    let mut parts: Vec<&str> = names(callee).collect();
    let Some(last) = parts.pop() else {
        return false;
    };
    let is_library = |part: &&str| LIBRARIES.contains(&part.to_ascii_lowercase().as_str());
    // `Result::expect` of Rust takes the value out. `expect(…)` has nothing before it.
    let is_expect = last == "expect" && parts.iter().all(|part| *part == "chai");
    let fails = is_failure(last, &parts);
    is_expect
        || fails
        || matches!(callee, "panic!" | "unreachable!")
        || parts.iter().any(is_library)
        || is_assertion_name(last)
}

/// `probe.Expect` of `probe.Expect<List<int>>`.
fn without_type_arguments(callee: &str) -> &str {
    let mut depth = 0;
    let start = callee.rfind(|ch: char| {
        depth += i32::from(ch == '>') - i32::from(ch == '<');
        ch == '<' && depth == 0
    });
    let ends_in_them = callee.ends_with('>');
    start
        .filter(|_| ends_in_them)
        .map_or(callee, |at| &callee[..at])
}

/// Whether this is `t.Fatal` or `fail`. The runner of a suite is one step further.
pub(super) fn is_failure(last: &str, before: &[&str]) -> bool {
    let on_runner = before.first().is_some_and(|first| RUNNERS.contains(first));
    let is_known = FAILURES.contains(&last) && on_runner && before.len() <= 2;
    is_known || last == "fail" && before.is_empty()
}

/// Whether a function of this name asserts, such as `assert_eq`, `assertThat`, or a helper
/// of the project like `check_assertions`.
pub(super) fn is_assertion_name(name: &str) -> bool {
    let lower = name.trim_end_matches('!').to_ascii_lowercase();
    lower.contains("assert")
        || NAMES.contains(&lower.as_str())
        || name.starts_with("should")
        || expects(name)
        || MACROS.iter().any(|start| name.starts_with(start))
}

/// Whether this is a call like `probe.ExpectMessage` or `probe.expectMsg`. The `expect_err` of
/// Rust takes a value out instead.
fn expects(name: &str) -> bool {
    let rest = name
        .strip_prefix("Expect")
        .or_else(|| name.strip_prefix("expect"));
    rest.is_some_and(|rest| rest.starts_with(char::is_uppercase))
}

/// The names of a callee, from the outside in, without what stands in brackets.
pub(super) fn names(callee: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0_i32;
    let parts = callee.split(move |ch: char| {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        depth > 0 || !(ch.is_alphanumeric() || matches!(ch, '_' | '$'))
    });
    parts.filter(|part| !part.is_empty())
}

pub(super) fn last_name(callee: &str) -> Option<&str> {
    names(callee).last()
}

#[cfg(test)]
mod tests {
    use super::asserts;

    #[test]
    fn knows_the_assertions_of_each_library() {
        for callee in [
            "assert",
            "assert_eq!",
            "self.assertEqual",
            "np.testing.assert_allclose",
            "pytest.raises",
            "assertThat",
            "Assert.Equal",
            "require.NoError",
            "t.Fatalf",
            "expect",
            "chai.expect",
            "EXPECT_EQ",
            "BOOST_CHECK_EQUAL",
            "ck_assert_int_eq",
            "mock.Verify",
            "verify",
            "value.Should",
            "panic!",
            "mock.assert_called_once_with",
            "probe.ExpectNextUserMessageAsync<string>",
            "probe.expectMsg",
        ] {
            assert!(asserts(callee), "{callee} asserts");
        }
        for callee in [
            "total",
            "value.expect",
            "value.expect_err",
            "expected",
            "verifyToken",
            "log.Error().Msg",
            "fmt.Errorf",
            "log.Fatalf",
            "require",
            "println!",
        ] {
            assert!(!asserts(callee), "{callee} does not assert");
        }
    }
}

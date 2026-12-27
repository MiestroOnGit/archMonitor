//! What an assertion rules out, from its text without spaces.

mod words;

use super::names::{asserts, is_failure, names, LIBRARIES, RUNNERS};
use archmonitor_plugin_api::Strength;
use words::{
    AT_LEAST, COMPARES, COMPARES_ARGUMENTS, COMPARES_MACROS, COUNTS, HOLDS, KIND, PRESENCE,
    WILDCARDS,
};

pub(super) fn strength(text: &str) -> Strength {
    let calls = Calls::of(text);
    if is_constant(text, &calls) {
        Strength::Constant
    } else if is_presence(text, &calls) {
        Strength::Presence
    } else {
        Strength::Value
    }
}

/// The calls of a chain such as `expect(a,b).toBe(c)`.
struct Calls<'a> {
    /// The text without what stands in brackets and quotes: `expect().toBe()`.
    outline: String,
    /// The arguments of each call.
    arguments: Vec<Vec<&'a str>>,
}

impl<'a> Calls<'a> {
    fn of(text: &'a str) -> Self {
        let mut calls = Calls {
            outline: String::new(),
            arguments: Vec::new(),
        };
        let mut start = 0;
        for (at, ch, depth) in unquoted(text) {
            let is_outer = depth == 0 || depth == 1 && matches!(ch, '(' | ')');
            if is_outer {
                calls.outline.push(ch);
            }
            if depth != 1 || !matches!(ch, '(' | ')' | ',') {
                continue;
            }
            if ch == '(' {
                calls.arguments.push(Vec::new());
            } else if let Some(arguments) = calls.arguments.last_mut() {
                let argument = &text[start..at];
                arguments.extend((!argument.is_empty()).then_some(argument));
            }
            start = at + ch.len_utf8();
        }
        calls
    }

    /// The names before the first bracket: `Assert`, `True` of `Assert.True(ok)`.
    fn root(&self) -> Vec<&str> {
        names(self.outline.split('(').next().unwrap_or("")).collect()
    }
}

/// The characters outside of quotes, with how many brackets are around them. A bracket
/// counts itself.
fn unquoted(text: &str) -> impl Iterator<Item = (usize, char, usize)> + '_ {
    let (mut quote, mut escaped, mut depth) = (None, false, 0_usize);
    text.char_indices().filter_map(move |(at, ch)| {
        if let Some(open) = quote {
            let ends = ch == open && !escaped;
            escaped = ch == '\\' && !escaped;
            quote = (!ends).then_some(open);
            return None;
        }
        match ch {
            '"' | '\'' | '`' => {
                quote = Some(ch);
                return None;
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                return Some((at, ch, depth + 1));
            }
            _ => {}
        }
        Some((at, ch, depth))
    })
}

/// Whether no value of the code under test can make the assertion fail.
fn is_constant(text: &str, calls: &Calls) -> bool {
    if let Some(statement) = text.strip_prefix("assert ") {
        let end = unquoted(statement).find(|(_, ch, depth)| *ch == ',' && *depth == 0);
        let condition = &statement[..end.map_or(statement.len(), |(at, _, _)| at)];
        let fails = FALSE.contains(&condition);
        return !fails && is_literal(condition) || always_holds(condition);
    }
    let root = calls.root();
    let Some((last, before)) = root.split_last() else {
        return false;
    };
    let is_library = |part: &&str| {
        *part == "chai"
            || RUNNERS.contains(part)
            || LIBRARIES.contains(&part.to_ascii_lowercase().as_str())
    };
    let called = calls.outline.split('(').next().unwrap_or("");
    // A mock with a name asserts how the code called it, also when all arguments are known.
    if !asserts(called) || is_failure(last, before) || !before.iter().all(is_library) {
        return false;
    }
    let arguments = || {
        calls
            .arguments
            .iter()
            .flatten()
            .filter(|part| **part != "t")
    };
    // One that always fails says that the test must not get there.
    let first = arguments().next();
    if HOLDS.contains(last) && first.is_some_and(|part| FALSE.contains(part)) {
        return false;
    }
    let holds = HOLDS.contains(last) && first == Some(&"true");
    holds
        || arguments().any(|part| always_holds(part))
        || at_least_zero(calls)
        || compares_arguments(last)
            && arguments().next().is_some()
            && arguments().all(|part| is_literal(part))
}

const FALSE: &[&str] = &["False", "false"];

fn compares_arguments(name: &str) -> bool {
    HOLDS.contains(&name)
        || COMPARES_ARGUMENTS.contains(&name)
        || COMPARES_MACROS.iter().any(|start| name.starts_with(start))
}

fn is_literal(text: &str) -> bool {
    let is_number = !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit());
    let is_word = matches!(
        text,
        "False" | "None" | "True" | "false" | "nil" | "null" | "true"
    );
    let is_text = text.starts_with(['"', '\'', '`'])
        && unquoted(text).next().is_none()
        && !has_placeholder(text);
    is_number || is_word || is_text
}

/// Whether a text contains a value, as `${name}` and `$name` do.
fn has_placeholder(text: &str) -> bool {
    text.match_indices('$').any(|(at, _)| {
        text[at + 1..].starts_with(|next: char| next == '{' || next == '_' || next.is_alphabetic())
    })
}

/// `found||true`, or a length that is at least zero.
fn always_holds(condition: &str) -> bool {
    let ends = ["||true", " or True", ")or True"];
    if ends.iter().any(|end| condition.ends_with(end)) {
        return true;
    }
    let count = condition
        .strip_suffix(">=0")
        .or_else(|| condition.strip_suffix(">-1"));
    count.is_some_and(is_count)
}

fn at_least_zero(calls: &Calls) -> bool {
    let names: Vec<&str> = names(&calls.outline).collect();
    let arguments: Vec<&&str> = calls.arguments.iter().flatten().collect();
    let is_known = names.iter().any(|name| AT_LEAST.contains(name));
    is_known
        && arguments
            .windows(2)
            .any(|pair| *pair[1] == "0" && is_count(pair[0]))
}

/// Whether this is a single expression that counts something.
fn is_count(text: &str) -> bool {
    let is_single = !text.contains("&&") && !text.contains(" and ");
    let is_length = text.starts_with("len(") && text.ends_with(')');
    is_single && (is_length || COUNTS.iter().any(|end| text.ends_with(end)))
}

/// Whether the assertion holds for any value, as long as there is one.
fn is_presence(text: &str, calls: &Calls) -> bool {
    let is_single = |part: &str| {
        let compares = COMPARES.iter().any(|call| calls.outline.contains(call));
        KIND.iter().any(|kind| part.contains(kind))
            || !compares && PRESENCE.iter().any(|known| part.contains(known))
            || !compares && is_above_zero(part)
    };
    let joined = text.replace(")and ", ") and ");
    let mut parts = joined.split("&&").flat_map(|part| part.split(" and "));
    let last = calls.arguments.last().filter(|last| !last.is_empty());
    let takes_any = last.is_some_and(|last| last.iter().all(|part| is_wildcard(part)));
    takes_any || parts.all(is_single)
}

fn is_wildcard(argument: &str) -> bool {
    WILDCARDS.iter().any(|start| argument.starts_with(start)) && !argument.contains(" for ")
}

/// `rows.length>0`, but not `share>0.5`.
fn is_above_zero(text: &str) -> bool {
    let mut found = text.match_indices(">0");
    found.any(|(at, _)| {
        let next = text[at + 2..].chars().next();
        !next.is_some_and(|ch| ch == '.' || ch.is_alphanumeric())
    })
}

#[cfg(test)]
mod tests {
    use super::strength;
    use archmonitor_plugin_api::Strength;

    fn check(expected: Strength, texts: &[&str]) {
        for text in texts {
            assert_eq!(strength(text), expected, "{text}");
        }
    }

    #[test]
    fn knows_what_can_never_fail() {
        check(
            Strength::Constant,
            &[
                "assert!(true)",
                "assert True",
                "assert True,f'{total}'",
                "expect(true).toBe(true)",
                "assertTrue(true)",
                "assertTrue(true,\"a (b), c\")",
                "assertTrue(true,\"total \"+total)",
                "assert.True(t,true)",
                "assert.ok(true,'Agent file exists')",
                "expect(1).toBe(1)",
                "assert!(found||true)",
                "assert found or True",
                "expect(rows.length).toBeGreaterThanOrEqual(0)",
                "self.assertGreaterEqual(len(rows),0)",
                "assert True,'x'",
                "assert!(rows.len()>=0)",
                "assert len(rows)>=0",
                "REQUIRE(true)",
            ],
        );
    }

    #[test]
    fn knows_what_only_looks_for_a_value() {
        check(
            Strength::Presence,
            &[
                "expect(user).toBeDefined()",
                "assert user is not None",
                "assert!(x.is_some())",
                "BOOST_CHECK(found!=NULL)",
                "BOOST_CHECK(found!=nullptr)",
                "expect(typeof id).toEqual('string')",
                "expect(Array.isArray(rows)).toBe(true)",
                "assertThatThrownBy(()->run(1)).isInstanceOf(Broken.class)",
                "expect(result).toEqual(expect.any(Number))",
                "verify(store).save(any())",
                "assert len(rows)>0",
                "assert user is not None and isinstance(user,User)",
            ],
        );
    }

    #[test]
    fn knows_what_compares_a_value() {
        check(
            Strength::Value,
            &[
                "expect(total(1,2)).toBe(3)",
                "assert_eq!(a,b)",
                "assertEquals(3,total)",
                "mock.save.assert_called_once_with(\"a\",5)",
                "expect('old' in module).toBe(false)",
                "assert\"Union\"in schema or\"str\"in schema",
                "fail(\"expected an error\")",
                "assert False,'must raise'",
                "assertTrue(false,\"must throw\")",
                "panic!(\"Expected a bar\")",
                "assert.fail(`no ${name}`)",
                "assert_pdf_parseable(\"arabic.pdf\",\"Arabic\")",
                "assertCommandOutput(\"echo 1\",\"1\")",
                "expect(`${BASE}/reload`).toBe(`/session/${ID}/reload`)",
                "assertThatThrownBy(()->run(1)).isInstanceOf(Broken.class).hasMessage(\"no\")",
                "expect(save).toHaveBeenCalledWith(expect.objectContaining({id:expect.any(String)}))",
                "assert share>0.5",
                "assert any(row.id==3 for row in rows)",
                "assert user is not None and user.id==3",
                "assert len(rows)>=0 and rows[0]==1",
            ],
        );
    }
}

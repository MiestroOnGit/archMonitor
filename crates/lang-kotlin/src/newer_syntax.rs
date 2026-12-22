//! Valid Kotlin that the grammar misreads, rewritten to a form of the same length
//! that it can read, so that lines and columns stay right.
//!
//! - `open()` and other calls of a function that is named like a modifier. The
//!   grammar takes the word for a modifier and gives up on the whole class.
//! - `suspend { … }` as a value.
//! - `is A if x ->`, a guard in a `when`.
//! - `interface Clock { fun now(): Long }` on one line.

use archmonitor_plugin_api::SourceFile;

const MODIFIERS: &[&str] = &[
    "abstract",
    "actual",
    "crossinline",
    "expect",
    "external",
    "final",
    "infix",
    "inline",
    "internal",
    "lateinit",
    "noinline",
    "open",
    "override",
    "private",
    "protected",
    "public",
    "sealed",
    "suspend",
    "tailrec",
    "vararg",
];

/// The files in a form that the grammar can read.
pub(crate) fn readable(files: &[SourceFile]) -> Vec<SourceFile> {
    let rewrite = |file: &SourceFile| {
        let lines = file.contents.split_inclusive('\n');
        SourceFile {
            contents: lines.map(readable_line).collect(),
            ..file.clone()
        }
    };
    files.iter().map(rewrite).collect()
}

fn readable_line(line: &str) -> String {
    let mut out = line.to_string();
    for modifier in MODIFIERS {
        for (at, _) in line.match_indices(modifier) {
            let end = at + modifier.len();
            if is_call(&line[..at], &line[end..], modifier) {
                out.replace_range(end - 1..end, "_");
            }
        }
    }
    if let Some((start, end)) = guard(&out) {
        out.replace_range(start..end, &" ".repeat(end - start));
    }
    if let Some(at) = end_of_one_line_body(&out) {
        out.replace_range(at..at + 1, ";");
    }
    out
}

fn is_call(before: &str, after: &str, word: &str) -> bool {
    let previous = before.chars().next_back();
    let is_whole_word = previous.is_none_or(|ch| !(ch.is_alphanumeric() || "_.@`$".contains(ch)));
    // `fun open()` declares the function, and the grammar can read that.
    let before = before.trim_end();
    let is_declared = before.ends_with("fun") || before.ends_with('>') && !before.ends_with("->");
    let is_lambda = word == "suspend" && after.trim_start().starts_with('{');
    is_whole_word && !is_declared && (after.starts_with('(') || is_lambda)
}

/// The range of ` if x` in `is A if x -> …`.
fn guard(line: &str) -> Option<(usize, usize)> {
    let start = line.find(" if ")?;
    let condition = line[..start].trim_start();
    let is_condition = condition.starts_with("is ") || condition.starts_with("!is ") || {
        let is_name = |ch: char| ch.is_alphanumeric() || "_.\"".contains(ch);
        !condition.is_empty() && condition != "else" && condition.chars().all(is_name)
    };
    let end = start + line[start..].find("->")? - 1;
    (is_condition && end > start).then_some((start, end))
}

/// The space before the last `}` of a type whose last member has no body.
fn end_of_one_line_body(line: &str) -> Option<usize> {
    let body = line.trim_end().strip_suffix(" }")?;
    let is_type = ["interface ", "abstract class ", "sealed class "]
        .iter()
        .any(|keyword| body.contains(keyword));
    let member = body.rsplit_once('{')?.1.rsplit(';').next()?;
    let is_open = member.contains("fun ") && !member.contains(['=', '}']);
    (is_type && is_open).then_some(body.len())
}

#[cfg(test)]
mod tests {
    use super::readable_line;

    #[test]
    fn misread_code_is_rewritten() {
        for (line, expected) in [
            ("        open()\n", "        ope_()\n"),
            (
                "if (a) private(1) else open()",
                "if (a) privat_(1) else ope_()",
            ),
            ("else -> open()", "else -> ope_()"),
            ("val f = suspend { 1 }", "val f = suspen_ { 1 }"),
            ("    is A if x.y -> 1", "    is A        -> 1"),
            (
                "interface Clock { fun now(): Long }\n",
                "interface Clock { fun now(): Long;}\n",
            ),
        ] {
            assert_eq!(readable_line(line), expected);
        }
    }

    #[test]
    fn other_code_stays() {
        for line in [
            "open class A",
            "private fun open() {}",
            "fun <T> open(t: T) {}",
            "fun File.open() {}",
            "door.open()",
            "reopen()",
            "class A internal constructor(b: B)",
            "suspend fun f() {}",
            "val x = if (a) 1 else 2",
            "x -> if (a) 1 else 2",
            "else -> 1",
            "interface A { fun f() = 1 }",
            "interface A { }",
            "class A { fun f() { g() } }",
        ] {
            assert_eq!(readable_line(line), line);
        }
    }
}

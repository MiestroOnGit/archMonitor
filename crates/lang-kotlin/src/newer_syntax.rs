//! Valid Kotlin that the grammar misreads, rewritten to a form of the same length
//! that it can read, so that lines and columns stay right.
//!
//! - `open()` and other calls of a function that is named like a modifier. The
//!   grammar takes the word for a modifier and gives up on the whole class. It
//!   reads `suspend() -> Unit`, the type of a function, as it is.
//! - `suspend { … }` as a value.
//! - `is A if x ->`, a guard in a `when`, in `when_guards`.
//! - `class A { val x = 1 }` on one line, in `type_bodies`.

use crate::type_bodies::end_last_members;
use crate::when_guards::blank_guards;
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
    let rewrite = |file: &SourceFile| SourceFile {
        contents: readable_text(&file.contents),
        ..file.clone()
    };
    files.iter().map(rewrite).collect()
}

/// The source in that form. Each line and column stays where it is.
pub(crate) fn readable_text(source: &str) -> String {
    let lines = source.split_inclusive('\n').map(rename_calls);
    end_last_members(&blank_guards(&lines.collect::<String>()))
}

/// `open()` becomes `ope_()`, a call like any other.
fn rename_calls(line: &str) -> String {
    let mut out = line.to_string();
    for modifier in MODIFIERS {
        for (at, _) in line.match_indices(modifier) {
            let end = at + modifier.len();
            if is_call(&line[..at], &line[end..], modifier) {
                out.replace_range(end - 1..end, "_");
            }
        }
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
    // `suspend() -> Unit` is the type of a function.
    let behind = behind_parentheses(after).map(str::trim_start);
    let is_type = word == "suspend" && behind.is_some_and(|behind| behind.starts_with("->"));
    is_whole_word && !is_declared && !is_type && (after.starts_with('(') || is_lambda)
}

/// What follows the parentheses that `text` starts with, when they close on its
/// line.
fn behind_parentheses(text: &str) -> Option<&str> {
    let mut depth = 0;
    for (at, ch) in text.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return (ch == ')').then(|| &text[at + 1..]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::readable_text;

    #[test]
    fn misread_code_is_rewritten() {
        for (source, expected) in [
            ("        open()\n", "        ope_()\n"),
            (
                "if (a) private(1) else open()",
                "if (a) privat_(1) else ope_()",
            ),
            ("else -> open()", "else -> ope_()"),
            ("val f = suspend { 1 }", "val f = suspen_ { 1 }"),
            ("val x = suspend(f()) + 1", "val x = suspen_(f()) + 1"),
            ("run(suspend(1), { x -> x })", "run(suspen_(1), { x -> x })"),
            (
                "when (a) {\n    is A if x.y -> 1\n}",
                "when (a) {\n    is A        -> 1\n}",
            ),
            (
                "when (a) { is A if open() -> object : B { val x = 1 } }",
                "when (a) { is A           -> object : B { val x = 1;} }",
            ),
        ] {
            assert_eq!(readable_text(source), expected);
        }
    }

    #[test]
    fn text_outside_ascii_keeps_its_characters_whole() {
        for (source, expected) in [
            (
                "val größe = open() // öffnen",
                "val größe = ope_() // öffnen",
            ),
            ("«open()»", "«ope_()»"),
            ("größe.open() + öopen()", "größe.open() + öopen()"),
            ("class Maß { val größe = 1 }", "class Maß { val größe = 1;}"),
        ] {
            assert_eq!(readable_text(source), expected);
        }
    }

    #[test]
    fn other_code_stays() {
        for source in [
            "open class A",
            "private fun open() {}",
            "fun <T> open(t: T) {}",
            "fun File.open() {}",
            "door.open()",
            "reopen()",
            "class A internal constructor(b: B)",
            "suspend fun f() {}",
            "class A(val block: suspend() -> Unit, val port: Port) : Port",
            "fun f(block: suspend(Int) -> Unit) {}",
            "val f: (suspend(Int, (Int) -> Int) -> Unit)? = null",
            "val all: List<suspend()->Unit> = emptyList()",
            "val x = if (a) 1 else 2",
            "x -> if (a) 1 else 2",
            "else -> 1",
            "return if (ok) items.map { item -> item + 1 } else emptyList()",
            "is String -> if (ok) items.map { item -> item + 1 } else emptyList()",
            "/*\nTabelle der Zustände:\n    offen if geprüft\n    größe if maß-> klein\n*/\n",
        ] {
            assert_eq!(readable_text(source), source);
        }
    }

    #[test]
    fn any_text_keeps_its_length_and_lines() {
        let source = "class Maß(val größe: Int) { val f = suspend { open() } }\n\
            /* é /* ü */ ö */ val s = \"ä${ when (x) { is A if ö-> 'ß'; else if é -> \"\"\"ü${y}\"\"\" } }\\\"\"\n\
            fun f(x: Any) = when (x) {\n    is É if x.any { it -> it > 1 }-> `ö`\n    else -> 2 // ü\n}\n";
        let ends = source.char_indices().map(|(at, _)| at);
        for at in ends.chain([source.len()]) {
            for text in [&source[..at], &source[at..]] {
                let readable = readable_text(text);
                assert_eq!(readable.len(), text.len(), "{text}");
                let lines = |text: &str| text.matches('\n').count();
                assert_eq!(lines(&readable), lines(text), "{text}");
            }
        }
    }
}

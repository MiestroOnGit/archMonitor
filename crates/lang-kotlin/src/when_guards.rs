//! `is A if x -> …`, the guard of a `when` entry, which the grammar does not
//! know. Blanks in its place keep lines and columns right.
//!
//! An `if` is a guard when it stands right behind the condition of an entry, or
//! behind the `else` of one. An `if` expression cannot stand there, because it
//! needs an operator or the start of a statement before it. Only a `when` with a
//! subject has guards, and only the entries right between its braces.
//!
//! The condition must end on the line of the `if`, and the `->` must follow on
//! it. A line goes on while parentheses are open.

mod entry;

use crate::tokens::{Token, Tokens};
use entry::Entry;
use std::ops::Range;

/// The source with a blank for each byte of a guard.
pub(crate) fn blank_guards(source: &str) -> String {
    let mut bytes = source.as_bytes().to_vec();
    for guard in guards(source) {
        // Braces in a guard may hold lines.
        let on_line = |byte: &&mut u8| !matches!(**byte, b'\n' | b'\r');
        bytes[guard]
            .iter_mut()
            .filter(on_line)
            .for_each(|byte| *byte = b' ');
    }
    // A guard runs from `if` to `->`, so no character is cut in two.
    String::from_utf8(bytes).unwrap_or_else(|_| source.to_string())
}

/// Each guard, from its `if` to the `->` of the entry.
fn guards(source: &str) -> Vec<Range<usize>> {
    let mut whens = Whens {
        bytes: source.as_bytes(),
        scopes: Vec::new(),
        guards: Vec::new(),
    };
    for (at, token) in Tokens::new(source) {
        match token {
            Token::Word(word) => whens.word(at, word),
            Token::Text => whens.scope().entry.complete(true),
            Token::Template => whens.scopes.push(Scope::default()),
            Token::Punctuation(byte) => whens.punctuation(at, byte),
        }
    }
    whens.guards
}

struct Whens<'a> {
    bytes: &'a [u8],
    scopes: Vec<Scope>,
    guards: Vec<Range<usize>>,
}

/// What one pair of braces holds, or the template of a string.
#[derive(Default)]
struct Scope {
    /// Whether these are the braces of a `when` with a subject.
    has_entries: bool,
    /// The depth of parentheses and brackets.
    depth: u32,
    /// Each `when` whose braces may follow. The subject of one may hold another.
    whens: Vec<When>,
    /// The `if` expressions outside parentheses that have no `else` yet. The
    /// next `else` belongs to one of them, on any line.
    open_ifs: u32,
    entry: Entry,
}

struct When {
    /// The depth of the keyword.
    depth: u32,
    has_subject: bool,
}

impl Scope {
    fn close_paren(&mut self) {
        self.depth = self.depth.saturating_sub(1);
        self.whens.retain(|when| when.depth <= self.depth);
        if let Some(when) = self.whens.last_mut() {
            when.has_subject |= when.depth == self.depth;
        }
    }

    /// The scope of the braces that open here.
    fn open_brace(&mut self) -> Scope {
        let when = self.whens.pop_if(|when| when.depth == self.depth);
        Scope {
            has_entries: when.is_some_and(|when| when.has_subject),
            ..Scope::default()
        }
    }

    /// Pass an `if` outside parentheses.
    fn pass_if(&mut self, at: usize) {
        match self.entry {
            Entry::Condition {
                is_complete: true, ..
            } if self.has_entries => self.entry = Entry::Guard(at),
            _ => {
                self.open_ifs += 1;
                self.entry.end();
            }
        }
    }

    /// Pass a line break. A line goes on while parentheses are open. A guard has
    /// its `->` on its line, so an `if` without one is an expression.
    fn end_line(&mut self) {
        if self.depth > 0 {
            return;
        }
        if let Entry::Guard(_) = self.entry {
            self.open_ifs += 1;
        }
        self.entry = Entry::default();
    }

    /// Pass an `else` outside parentheses. It is the condition of an entry
    /// unless an `if` expression waits for it.
    fn pass_else(&mut self) {
        let is_entry = self.open_ifs == 0;
        self.open_ifs = self.open_ifs.saturating_sub(1);
        self.entry.complete(is_entry);
    }

    /// Pass a `->` outside parentheses. Returns where the guard of the entry
    /// starts.
    fn pass_arrow(&mut self) -> Option<usize> {
        let entry = std::mem::replace(&mut self.entry, Entry::Rest);
        if !matches!(entry, Entry::Rest) {
            // An entry starts, so an `if` before it gets no `else`. The `->` of
            // a function type in the rest of an entry starts none.
            self.open_ifs = 0;
        }
        match entry {
            Entry::Guard(start) => Some(start),
            _ => None,
        }
    }
}

impl Whens<'_> {
    fn scope(&mut self) -> &mut Scope {
        if self.scopes.is_empty() {
            self.scopes.push(Scope::default());
        }
        let last = self.scopes.len() - 1;
        &mut self.scopes[last]
    }

    fn word(&mut self, at: usize, word: &[u8]) {
        let scope = self.scope();
        match word {
            b"when" => scope.whens.push(When {
                depth: scope.depth,
                has_subject: false,
            }),
            b"if" if scope.depth == 0 => return scope.pass_if(at),
            b"else" if scope.depth == 0 => return scope.pass_else(),
            _ => {}
        }
        scope.entry.pass_word(word);
    }

    fn punctuation(&mut self, at: usize, byte: u8) {
        let is_arrow = byte == b'-' && self.bytes.get(at + 1) == Some(&b'>');
        let scope = self.scope();
        match byte {
            b' ' | b'\t' | b'\r' => return,
            b'\n' => scope.end_line(),
            // `if (a) 1; else 2` is one expression, so an open `if` stays open.
            b';' => scope.entry = Entry::default(),
            b'(' | b'[' => scope.depth += 1,
            b')' | b']' => scope.close_paren(),
            b'{' => {
                let inner = scope.open_brace();
                self.scopes.push(inner);
            }
            b'}' => {
                self.scopes.pop();
            }
            b'-' if is_arrow && scope.depth == 0 => {
                let guard = scope.pass_arrow().map(|start| start..at);
                self.guards.extend(guard);
            }
            _ => {}
        }
        self.scope().entry.pass_punctuation(byte);
    }
}

#[cfg(test)]
mod tests {
    use super::blank_guards;

    /// The entries between the braces of a `when` with a subject.
    fn in_when(entries: &str) -> String {
        format!("fun f(x: Any) = when (x) {{\n{entries}\n}}\n")
    }

    #[test]
    fn guards_are_blanked() {
        for (entries, expected) in [
            ("    is A if x.y -> 1", "    is A        -> 1"),
            ("    !is A if x -> 1", "    !is A      -> 1"),
            ("    is List<*> if x -> 1", "    is List<*>      -> 1"),
            (
                "    is Map<A, B<C>>? if x -> 1",
                "    is Map<A, B<C>>?      -> 1",
            ),
            ("    1 if x -> 1", "    1      -> 1"),
            ("    \"a\" if x -> 1", "    \"a\"      -> 1"),
            ("    'a' if x -> 1", "    'a'      -> 1"),
            ("    null if x -> 1", "    null      -> 1"),
            ("    Color.RED if x -> 1", "    Color.RED      -> 1"),
            ("    in 1..9 if x -> 1", "    in 1..9      -> 1"),
            ("    !in list if x -> 1", "    !in list      -> 1"),
            ("    of<A>(1)[0]!! if x -> 1", "    of<A>(1)[0]!!      -> 1"),
            ("    1 shl 2 if x -> 1", "    1 shl 2      -> 1"),
            ("    a < b if x -> 1", "    a < b      -> 1"),
            ("    else if x -> 1", "    else      -> 1"),
            ("    is A if x-> 1", "    is A     -> 1"),
            ("    is A, is B if x -> 1", "    is A, is B      -> 1"),
            (
                "    is A if x > 1 && if (y) a else b -> 1",
                "    is A                             -> 1",
            ),
            (
                "    is A if x.any { it -> it > 1 } -> 1",
                "    is A                           -> 1",
            ),
            (
                "    is A if x -> if (y) 1 else 2",
                "    is A      -> if (y) 1 else 2",
            ),
            (
                "    is A if x -> 1; else if y -> 2",
                "    is A      -> 1; else      -> 2",
            ),
            (
                "    is A -> if (a) 1 else 2\n    else if x -> 3",
                "    is A -> if (a) 1 else 2\n    else      -> 3",
            ),
            (
                "    is A -> if (a) b()\n    is B -> 2\n    else if x -> 3",
                "    is A -> if (a) b()\n    is B -> 2\n    else      -> 3",
            ),
            (
                "    is A if x.all {\n        it > 1\n    } -> 1",
                "    is A           \n              \n      -> 1",
            ),
            (
                "    is A if all(\n        x) -> 1",
                "    is A        \n           -> 1",
            ),
        ] {
            assert_eq!(blank_guards(&in_when(entries)), in_when(expected));
        }
    }

    #[test]
    fn guards_in_any_when_with_a_subject_are_blanked() {
        for (source, expected) in [
            (
                "val y = when (x) { is A if b -> 1; else -> 2 }",
                "val y = when (x) { is A      -> 1; else -> 2 }",
            ),
            (
                "when (val v = run { 1 })\n{\n    1 if b -> 1\n}",
                "when (val v = run { 1 })\n{\n    1      -> 1\n}",
            ),
            (
                "when (x) { 1 -> when (y) {\n    2 if b -> 3\n} }",
                "when (x) { 1 -> when (y) {\n    2      -> 3\n} }",
            ),
            (
                "when (when (x) { 1 if a -> 2; else -> 3 }) { 2 if b -> 1 }",
                "when (when (x) { 1      -> 2; else -> 3 }) { 2      -> 1 }",
            ),
            (
                "val s = \"${when (x) { 1 if b -> 2; else -> 3 }}\"",
                "val s = \"${when (x) { 1      -> 2; else -> 3 }}\"",
            ),
        ] {
            assert_eq!(blank_guards(source), expected);
        }
    }

    #[test]
    fn characters_outside_ascii_are_blanked_whole() {
        // A blank for each byte, so that columns stay right.
        for (condition, guard) in [("is Int", " if größe"), ("is Maß", " if größe > 3 ")] {
            let entries = format!("{condition}{guard}-> 1");
            let expected = format!("{condition}{}-> 1", " ".repeat(guard.len()));
            assert_eq!(blank_guards(&in_when(&entries)), in_when(&expected));
        }
    }

    #[test]
    fn an_if_expression_stays() {
        for entries in [
            "    is String -> if (ok) items.map { item -> item + 1 } else emptyList()",
            "    else -> return if (ok) items.map { item -> item + 1 } else emptyList()",
            "    else ->\n        return if (ok) items.map { item -> item + 1 } else emptyList()",
            "    else ->\n        return if (ok) items.map { item ->\n            item + 1\n        } else emptyList()",
            "    else ->\n        return if (ok) { x -> x + 1 } else { x -> x }",
            "    else ->\n        return if (n > 1) when (n) { 2 -> \"two\"; else -> \"many\" } else \"one\"",
            "    is A -> if (a) 1\n    else if (b) 2 else 3",
            "    is A -> if (a) 1\n    else if (b) f else g as (Int) -> Int",
            "    is A -> if (a) f as (Int) -> Int\n    else if (b) g else h as (Int) -> Int",
            "    is A -> if (a) 1; else if (b) f else g as (Int) -> Int",
            "    is A -> if (a) {\n        1\n    } else if (b) {\n        2\n    } else 3",
            "    is A ->\n        if (a) 1 else 2",
            "    is A -> y\n        ?: if (a) 1 else 2",
            // A condition may hold one, however odd that is.
            "    if (a) 1 else if (b) 2 else 3 -> 4",
            "    if (a) if (b) 1 else 2 else 3 -> 4",
            "    in if (a) 1..2 else 3..4 -> 3",
            "    in if (a) 1..2\n    else if (b) 3..4 else 5..6 -> 3",
            "    1 + if (a) 2 else 3 -> 3",
            "    1 shl if (a) 2 else 3 -> 3",
            "    a > if (b) 1 else 2 -> 3",
            "    a ?: if (b) 1 else 2 -> 3",
            "    of(if (a) 2 else 3) -> 3",
            "    of(\n        if (a) 2 else 3) -> 3",
        ] {
            assert_eq!(blank_guards(&in_when(entries)), in_when(entries));
        }
    }

    #[test]
    fn code_outside_the_entries_of_a_when_stays() {
        for source in [
            "return if (ok) items.map { item -> item + 1 } else emptyList()",
            "return if (ok) items.map { item ->\n    item + 1\n} else emptyList()",
            "return if (ok) { x -> x + 1 } else { x -> x }",
            "return if (n > 1) when (n) { 2 -> \"two\"; else -> \"many\" } else \"one\"",
            "val x = if (a) 1 else 2",
            "x -> if (a) 1 else 2",
            "is A if x -> 1",
            "when {\n    a > if (b) 1 else 2 -> 3\n    a if b -> 3\n}",
            "when (x) { 1 -> run {\n    a if b -> 3\n} }",
            "fun f() = when (x) { else -> 1 }\nfun g() {\n    a if b -> 3\n}",
            "/*\nwhen (x) {\n    größe if maß-> klein\n*/",
            "// when (x) {\n    is A if b -> 1",
            "val s = \"\"\"\nwhen (x) {\n    value if missing -> default\n\"\"\"",
            "val s = \"when (x) { is A if b -> 1 }\"",
        ] {
            assert_eq!(blank_guards(source), source);
        }
    }

    #[test]
    fn a_guard_that_lines_split_stays() {
        for entries in ["    is A if b\n        -> 1", "    is A\n        if b -> 1"] {
            assert_eq!(blank_guards(&in_when(entries)), in_when(entries));
        }
    }
}

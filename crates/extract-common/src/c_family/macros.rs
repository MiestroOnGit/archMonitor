//! Macros that stand where C++ has a declaration or a statement of its own.
//!
//! Macros are not expanded. Left as they are, `Q_OBJECT` before a `public:` makes
//! tree-sitter read the first member of the class as a bit field, and
//! `TEST_CASE("adds") { … }` is no function. The C++ frontend reads such a file with
//! these macros blanked out, or with code of the same shape in their place. Every line
//! and column stays where it is.
//!
//! Most of them are known by their form, so a macro needs no entry in a list: a name in
//! capitals where a declaration starts, with something behind it that a type cannot have.

use super::context::{is_macro_name, Context, Contexts};
use super::lexemes::{lexemes, Kind, Lexeme};
use super::test_names::{test_label, TestName};
use super::text::blank;
use std::ops::Range;

/// Words that can follow a macro, but not the name of a type.
const DECLARATION_STARTS: &[&str] = &[
    "auto",
    "bool",
    "char",
    "class",
    "consteval",
    "constexpr",
    "double",
    "enum",
    "explicit",
    "extern",
    "float",
    "friend",
    "inline",
    "int",
    "long",
    "mutable",
    "namespace",
    "private",
    "protected",
    "public",
    "short",
    "signed",
    "static",
    "struct",
    "template",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
];

/// Words that can stand in front of a type, and are none.
const NO_TYPES: &[&str] = &[
    "const",
    "constexpr",
    "explicit",
    "extern",
    "friend",
    "inline",
    "static",
    "virtual",
    "volatile",
];

/// The text for tree-sitter, or `None` if it has no such macro, and the names of the
/// functions that macros declare.
pub(super) fn without_macros(text: &str) -> (Option<String>, Vec<TestName>) {
    let mut reader = Reader {
        text,
        all: lexemes(text),
        contexts: Contexts::default(),
        edits: Vec::new(),
        tests: Vec::new(),
    };
    reader.read();
    if reader.edits.is_empty() {
        return (None, reader.tests);
    }
    let mut bytes = text.as_bytes().to_vec();
    for (range, code) in reader.edits {
        blank(&mut bytes[range.clone()]);
        bytes[range.start..range.start + code.len()].copy_from_slice(code.as_bytes());
    }
    (String::from_utf8(bytes).ok(), reader.tests)
}

struct Reader<'a> {
    text: &'a str,
    all: Vec<Lexeme>,
    contexts: Contexts,
    /// The ranges to blank out, each with the code that goes to its start.
    edits: Vec<(Range<usize>, &'static str)>,
    tests: Vec<TestName>,
}

impl Reader<'_> {
    fn read(&mut self) {
        // The first piece of the current statement, and whether it is the next one.
        let (mut head, mut starts) = (0, true);
        let mut at = 0;
        while at < self.all.len() {
            if starts {
                head = at;
            }
            let is_statement = starts || self.is_inner_statement(at);
            if let Some(next) = is_statement.then(|| self.read_macro(at)).flatten() {
                (at, starts) = (next, true);
                continue;
            }
            if matches!(self.word(at), Some("SIGNAL" | "SLOT")) {
                self.read_signature(at);
            } else if at > head && self.is_convention(at) {
                self.replace(at..at + 1, "");
            }
            let statement = &self.all[head..=at];
            starts = self.contexts.step(self.text, statement, starts);
            at += 1;
        }
    }

    /// Whether this is the statement behind an `if (…)` or `else`.
    fn is_inner_statement(&self, at: usize) -> bool {
        let before = at.checked_sub(1).map(|before| self.all[before]);
        self.contexts.current() == &Context::Code
            && before.is_some_and(|it| it.is(b')') || self.text[it.range()] == *"else")
    }

    /// Rewrite the macro at `at`, if one stands there. Returns where to go on. The next
    /// piece starts a statement, too.
    fn read_macro(&mut self, at: usize) -> Option<usize> {
        let word = self.word(at)?;
        let after = self.arguments_end(at + 1);
        let has_arguments = after > at + 1;
        match word {
            _ if self.contexts.current() == &Context::Enum => None,
            "class" => self.read_type_head(at + 1),
            "template" if self.is_sign(after, b'<') => Some(self.angles_end(after)),
            "foreach" | "Q_FOREACH" | "BOOST_FOREACH" if has_arguments => {
                self.read_loop(at, after);
                Some(after)
            }
            "forever" | "Q_FOREVER" if !has_arguments => self.replace(at..after, "for(;;)"),
            "Q_EMIT" => self.replace(at..at + 1, ""),
            "emit" if self.word(after).is_some() => self.replace(at..at + 1, ""),
            "public" | "protected" | "private" => self.read_slots(at + 1),
            "signals" | "Q_SIGNALS" if self.is_sign(after, b':') => {
                self.replace(at..after, "public");
                Some(after + 1)
            }
            _ if is_macro_name(word) => self.read_capitals(at, after, has_arguments),
            _ if has_arguments && self.contexts.current() == &Context::Outer => {
                let has_text = self.all[at..after].iter().any(|it| it.kind == Kind::Text);
                (has_text && self.is_sign(after, b'{')).then(|| self.read_test(at, after))
            }
            _ => None,
        }
    }

    /// `slots` of `public slots:`.
    fn read_slots(&mut self, at: usize) -> Option<usize> {
        let is_slots = matches!(self.word(at)?, "slots" | "Q_SLOTS") && self.is_sign(at + 1, b':');
        is_slots.then(|| self.replace(at..at + 1, ""))?;
        Some(at + 2)
    }

    /// `SIGNAL(moved(int))` holds a declaration, which cannot be an argument.
    fn read_signature(&mut self, at: usize) {
        let after = self.arguments_end(at + 1);
        if after > at + 3 {
            self.replace(at + 2..after - 1, "");
        }
    }

    /// Whether this is `WINAPI` in `void WINAPI Shop::run()`, which looks like a type around
    /// `Shop`. In `static HANDLE Shop::run()`, the name in capitals is the type.
    fn is_convention(&self, at: usize) -> bool {
        let is_name = self.word(at).is_some_and(is_macro_name) && self.word(at + 1).is_some();
        let is_scope = |it: &Lexeme| it.kind == Kind::Scope;
        if !is_name || !self.all.get(at + 2).is_some_and(is_scope) {
            return false;
        }
        let is_type = |word| !NO_TYPES.contains(&word) && !is_macro_name(word);
        let is_behind_type = match self.word(at - 1) {
            Some(word) => is_type(word),
            None => b"*&>".iter().any(|sign| self.is_sign(at - 1, *sign)),
        };
        is_behind_type && matches!(self.contexts.current(), Context::Outer | Context::Type(_))
    }

    /// `foreach (const auto &item, items)` is a loop over a range. Without a type, the
    /// variable is an outer one, which such a loop cannot have.
    fn read_loop(&mut self, at: usize, after: usize) {
        let comma = self
            .top_level(at + 1, after)
            .find(|it| self.is_sign(*it, b','));
        let Some(comma) = comma else {
            return;
        };
        if comma > at + 3 {
            self.replace(at..at + 1, "for");
            self.replace(comma..comma + 1, ":");
        } else {
            self.replace(at..at + 1, "while");
        }
    }

    /// `class MYLIB_EXPORT Sink` is a type `Sink`. Behind `struct` and `union`, the first
    /// name can be the type of a variable, so only a tree tells what it is.
    fn read_type_head(&mut self, at: usize) -> Option<usize> {
        let after = self.arguments_end(at + 1);
        let is_macro = self.word(at).is_some_and(is_macro_name);
        if is_macro && self.word(after).is_some_and(|name| name != "final") {
            self.replace(at..after, "");
        }
        None
    }

    /// Read a macro in capitals, whose arguments end at `after`.
    fn read_capitals(&mut self, at: usize, after: usize, has_arguments: bool) -> Option<usize> {
        let is_blank = if self.declares(after) {
            true
        } else if self.contexts.current() == &Context::Code {
            has_arguments && self.is_statement(at, after)
        } else if has_arguments && self.is_sign(after, b'{') {
            return Some(self.read_test(at, after));
        } else if let Some(next) = self.word(after) {
            let is_constructor = self.contexts.current() == &Context::Type(next.to_string());
            let is_function = self.is_sign(after + 1, b'(');
            if is_function && !is_constructor && !is_macro_name(next) {
                // The macro is the type of a function. `auto` says that it is not known.
                has_arguments.then(|| self.replace(at..after, "auto"))?;
                return Some(after);
            }
            self.ends_line(after)
        } else {
            self.ends_declaration(after)
        };
        is_blank.then(|| self.replace(at..after, ""))?
    }

    /// Whether a macro with arguments is a statement that cannot be a call: one with a body,
    /// as in `SECTION("a") { … }`, one without its `;`, or one with a type in it, as in
    /// `Q_D(const Shop);`.
    fn is_statement(&self, at: usize, after: usize) -> bool {
        if !self.is_sign(after, b';') {
            return self.is_sign(after, b'{') || self.word(after).is_some();
        }
        let is_first = |it: &usize| self.is_sign(it - 1, b'(') || self.is_sign(it - 1, b',');
        let is_type = |it| self.word(it) == Some("const") || self.declares(it);
        (at + 2..after).filter(is_first).any(is_type)
    }

    /// Whether nothing at `at` can go on with the declaration before it.
    fn ends_declaration(&self, at: usize) -> bool {
        self.all.get(at).is_none_or(|it| {
            let starts = matches!(it.kind, Kind::Sign(b'}' | b'~' | b'['));
            starts || matches!(it.kind, Kind::If | Kind::Else | Kind::EndIf)
        })
    }

    /// Whether the piece at `at` is the first one of its line.
    fn ends_line(&self, at: usize) -> bool {
        self.all[at].row > self.all[at - 1].row
    }

    /// Whether a type and a name start at `at`. Behind the name of a type, only one name
    /// can follow.
    fn declares(&self, mut at: usize) -> bool {
        if matches!(self.word(at), Some("const" | "volatile")) {
            at += 1;
        }
        let is_start = |word| DECLARATION_STARTS.contains(&word);
        if self.word(at).is_some_and(is_start) {
            return true;
        }
        if self.word(at).is_none() {
            return false;
        }
        at += 1;
        while self.all.get(at).is_some_and(|it| it.kind == Kind::Scope) {
            at += 2;
        }
        if self.is_sign(at, b'<') {
            at = self.angles_end(at);
        }
        while self.is_sign(at, b'*') || self.is_sign(at, b'&') {
            at += 1;
        }
        self.word(at).is_some()
    }

    /// Read a macro with a body behind it as a function without parameters. One with
    /// parameters is a function whose own name is in capitals.
    fn read_test(&mut self, at: usize, after: usize) -> usize {
        if let Some(name) = test_label(self.text, &self.all[at..after]) {
            let line = self.all[at].row as u32 + 1;
            self.tests.push(TestName { line, name });
            self.replace(at + 2..after - 1, "");
        }
        after
    }

    /// Put `code` in the place of these pieces. Returns where they end.
    fn replace(&mut self, pieces: Range<usize>, code: &'static str) -> Option<usize> {
        let end = pieces.end;
        let bytes = self.all[pieces.start].start..self.all[end - 1].end;
        self.edits.push((bytes, code));
        Some(end)
    }

    fn word(&self, at: usize) -> Option<&str> {
        let found = self.all.get(at).filter(|it| it.kind == Kind::Word)?;
        let word = &self.text[found.range()];
        (!word.starts_with(|ch: char| ch.is_ascii_digit())).then_some(word)
    }

    fn is_sign(&self, at: usize, sign: u8) -> bool {
        self.all.get(at).is_some_and(|it| it.is(sign))
    }

    /// Behind the `)` of the arguments that start at `at`, or `at` if none do.
    fn arguments_end(&self, at: usize) -> usize {
        if !self.is_sign(at, b'(') {
            return at;
        }
        let mut depth = 0;
        for (index, piece) in self.all.iter().enumerate().skip(at) {
            depth += i32::from(piece.is(b'(')) - i32::from(piece.is(b')'));
            if depth == 0 {
                return index + 1;
            }
        }
        at
    }

    /// The pieces directly between the parentheses at `open` and before `end`.
    fn top_level(&self, open: usize, end: usize) -> impl Iterator<Item = usize> + '_ {
        let mut depth = 0;
        (open..end).filter(move |at| {
            let piece = self.all[*at];
            let is_open = matches!(piece.kind, Kind::Sign(b'(' | b'[' | b'{'));
            let is_close = matches!(piece.kind, Kind::Sign(b')' | b']' | b'}'));
            depth += i32::from(is_open) - i32::from(is_close);
            depth == 1
        })
    }

    /// Behind the `>` that closes the `<` at `open`. One that nothing closes ends at the
    /// end of its statement.
    fn angles_end(&self, open: usize) -> usize {
        let mut depth = 0;
        for (index, piece) in self.all.iter().enumerate().skip(open) {
            match piece.kind {
                Kind::Sign(b'<') => depth += 1,
                Kind::Sign(b'>') => depth -= 1,
                Kind::Sign(b';' | b'{' | b'}') => return index,
                _ => {}
            }
            if depth == 0 {
                return index + 1;
            }
        }
        self.all.len()
    }
}

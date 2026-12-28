//! The arguments of a macro, and whether a call could have them.

use super::lexemes::{Kind, Lexeme};
use std::ops::Range;

/// Words that can follow a macro, but not the name of a type.
pub(super) const DECLARATION_STARTS: &[&str] = &[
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

/// Types of the standard library that the grammar reads as it reads `int`.
const GRAMMAR_TYPES: &[&str] = &[
    "char16_t",
    "char32_t",
    "char64_t",
    "char8_t",
    "charptr_t",
    "int16_t",
    "int32_t",
    "int64_t",
    "int8_t",
    "intptr_t",
    "max_align_t",
    "nullptr_t",
    "ptrdiff_t",
    "size_t",
    "ssize_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "uint8_t",
    "uintptr_t",
];

/// Operators that are words, and so look like the name of a type or a variable.
const OPERATORS: &[&str] = &[
    "alignof", "and", "bitand", "bitor", "co_await", "compl", "delete", "new", "not", "not_eq",
    "or", "sizeof", "xor",
];

/// The pieces between the parentheses of a macro.
pub(super) struct Arguments<'a> {
    pub(super) text: &'a str,
    pub(super) pieces: &'a [Lexeme],
}

impl Arguments<'_> {
    /// Whether one of them is a type or a declaration, as in `Q_D(const Shop)`.
    pub(super) fn have_declaration(&self) -> bool {
        self.has_declaration(0..self.pieces.len(), true)
    }

    /// Whether an argument of a call is a type or a declaration, where `is_call` says that
    /// this range holds arguments. Calls inside it count, too. In other parentheses, as in
    /// `(int)a` and `[](int a) { … }`, a type belongs to an expression.
    fn has_declaration(&self, range: Range<usize>, is_call: bool) -> bool {
        let (mut at, mut starts) = (range.start, is_call);
        while at < range.end {
            if starts && self.is_declaration(at) {
                return true;
            }
            let end = self.template_end(at).unwrap_or_else(|| self.group_end(at));
            let is_behind_name = at > 0 && self.name(at - 1).is_some();
            if self.is_sign(at, b'(') && self.has_declaration(at + 1..end - 1, is_behind_name) {
                return true;
            }
            starts = is_call && self.is_sign(at, b',');
            at = end;
        }
        false
    }

    /// Whether the argument at `at` is a type or a declaration. `Shop *shop` looks like
    /// `a * b`, and `Shop &&shop` like `a && b`. Both count as expressions, which the
    /// grammar reads without an error, because leaving out a condition would hide code.
    fn is_declaration(&self, at: usize) -> bool {
        let Some(first) = self.name(at) else {
            return false;
        };
        if matches!(first, "const" | "volatile") {
            return true;
        }
        if DECLARATION_STARTS.contains(&first) || GRAMMAR_TYPES.contains(&first) {
            // `int(a)` and `int{a}` are values.
            return !self.is_sign(at + 1, b'(') && !self.is_sign(at + 1, b'{');
        }
        let mut end = at + 1;
        while self
            .pieces
            .get(end)
            .is_some_and(|it| it.kind == Kind::Scope)
        {
            end += 2;
        }
        end = self.template_end(end).unwrap_or(end);
        if self.name(end).is_some() {
            return true;
        }
        while self.is_sign(end, b'*') || self.is_sign(end, b'&') {
            end += 1;
        }
        matches!(self.name(end), Some("const" | "volatile"))
    }

    /// Behind the `>` that closes the `<` at `open`. `None` if no template starts there, as
    /// in `a < b->c` and `a < b && c > d`.
    fn template_end(&self, open: usize) -> Option<usize> {
        if !self.is_sign(open, b'<') {
            return None;
        }
        let (mut at, mut depth) = (open, 0);
        loop {
            match self.pieces.get(at)?.kind {
                Kind::Sign(b'<') => depth += 1,
                Kind::Sign(b'>') => depth -= 1,
                _ if self.is_in_no_template(at) => return None,
                _ => {}
            }
            at = self.group_end(at);
            if depth == 0 {
                return Some(at);
            }
        }
    }

    /// Whether the piece at `at` belongs to a condition or a statement. Behind the `&&` of a
    /// type stands no value.
    fn is_in_no_template(&self, at: usize) -> bool {
        match self.pieces[at].kind {
            Kind::Word => matches!(self.word(at), "and" | "or"),
            Kind::Sign(b'-') => self.is_sign(at + 1, b'>'),
            Kind::Sign(b'&') if self.is_sign(at + 1, b'&') => {
                !b">,.".iter().any(|sign| self.is_sign(at + 2, *sign))
            }
            Kind::Sign(sign) => b";=|?)]}".contains(&sign),
            _ => false,
        }
    }

    /// Behind the bracket that closes the one at `at`, or behind the piece itself if it
    /// opens none.
    fn group_end(&self, at: usize) -> usize {
        let mut depth = 0;
        for (index, piece) in self.pieces.iter().enumerate().skip(at) {
            match piece.kind {
                Kind::Sign(b'(' | b'[' | b'{') => depth += 1,
                Kind::Sign(b')' | b']' | b'}') => depth -= 1,
                _ => {}
            }
            if depth <= 0 {
                return index + 1;
            }
        }
        at + 1
    }

    /// The name of a type or a variable at `at`.
    fn name(&self, at: usize) -> Option<&str> {
        self.pieces.get(at).filter(|it| it.kind == Kind::Word)?;
        let word = self.word(at);
        let is_number = word.starts_with(|ch: char| ch.is_ascii_digit());
        (!is_number && !OPERATORS.contains(&word)).then_some(word)
    }

    fn word(&self, at: usize) -> &str {
        &self.text[self.pieces[at].range()]
    }

    fn is_sign(&self, at: usize, sign: u8) -> bool {
        self.pieces.get(at).is_some_and(|it| it.is(sign))
    }
}

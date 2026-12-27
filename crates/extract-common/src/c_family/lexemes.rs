//! The words and signs of a C or C++ text, without its comments.

use super::text::{
    comment_end, conditional, directive_end, is_word, quoted_end, word_end, Conditional,
};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    /// A name, a keyword, or a number.
    Word,
    /// A string or a character.
    Text,
    /// `::`
    Scope,
    /// Any other sign, by its byte.
    Sign(u8),
    If,
    Else,
    EndIf,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Lexeme {
    pub(super) kind: Kind,
    pub(super) start: usize,
    pub(super) end: usize,
    /// The row, counted from 0.
    pub(super) row: usize,
}

impl Lexeme {
    pub(super) fn range(&self) -> Range<usize> {
        self.start..self.end
    }

    pub(super) fn is(&self, sign: u8) -> bool {
        self.kind == Kind::Sign(sign)
    }
}

pub(super) fn lexemes(text: &str) -> Vec<Lexeme> {
    let bytes = text.as_bytes();
    let mut found = Vec::with_capacity(bytes.len() / 6);
    let (mut at, mut row, mut is_line_start) = (0, 0, true);
    if bytes.starts_with(b"\xEF\xBB\xBF") {
        at = 3;
    }
    while at < bytes.len() {
        let start = at;
        let byte = bytes[start];
        let (end, kind) = match byte {
            b'\n' => {
                (at, row, is_line_start) = (at + 1, row + 1, true);
                continue;
            }
            b' ' | b'\t' | b'\r' | b'\x0b' | b'\x0c' | b'\\' => (at + 1, None),
            b'/' => match comment_end(bytes, at) {
                Some(end) => (end, None),
                None => (at + 1, Some(Kind::Sign(byte))),
            },
            b'#' if is_line_start => {
                let end = directive_end(bytes, at, |_| ());
                let kind = match conditional(&bytes[at + 1..end]) {
                    Conditional::If => Some(Kind::If),
                    Conditional::Else => Some(Kind::Else),
                    Conditional::End => Some(Kind::EndIf),
                    Conditional::No => None,
                };
                (end, kind)
            }
            b'"' | b'\'' => (quoted_end(bytes, at), Some(Kind::Text)),
            _ if is_word(byte) => {
                let end = word_end(bytes, at);
                // The prefix of a raw string belongs to it.
                let is_text = bytes[end - 1] == b'"';
                (end, Some(if is_text { Kind::Text } else { Kind::Word }))
            }
            b':' if bytes.get(at + 1) == Some(&b':') => (at + 2, Some(Kind::Scope)),
            _ => (at + 1, Some(Kind::Sign(byte))),
        };
        at = end.min(bytes.len());
        let lexeme = |kind| Lexeme {
            kind,
            start,
            end: at,
            row,
        };
        found.extend(kind.map(lexeme));
        is_line_start &= kind.is_none();
        let breaks = bytes[start..at].iter().filter(|byte| **byte == b'\n');
        row += breaks.count();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::{lexemes, Kind};

    #[test]
    fn comments_and_directives_are_no_code() {
        let text = "// a\n#define X { \\\n }\nR\"(})\" f(1'000); /* { */\n#if A\n#endif\nb";
        let found = lexemes(text);
        let words: Vec<(&str, usize)> =
            found.iter().map(|it| (&text[it.range()], it.row)).collect();
        assert_eq!(
            words,
            [
                ("R\"(})\"", 3),
                ("f", 3),
                ("(", 3),
                ("1'000", 3),
                (")", 3),
                (";", 3),
                ("#if A", 4),
                ("#endif", 5),
                ("b", 6),
            ]
        );
        assert_eq!(found[0].kind, Kind::Text);
        assert_eq!((found[6].kind, found[7].kind), (Kind::If, Kind::EndIf));
    }
}

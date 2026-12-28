//! Reading C and C++ text piece by piece, without a grammar.

use std::ops::Range;

/// What a preprocessor line does to the lines around it.
#[derive(Clone, Copy)]
pub(super) enum Conditional {
    If,
    Else,
    End,
    /// `#define`, `#include`, and the rest.
    No,
}

/// Replaces the text by spaces. Line breaks stay.
pub(super) fn blank(code: &mut [u8]) {
    let in_line = code
        .iter_mut()
        .filter(|byte| !matches!(byte, b'\n' | b'\r'));
    in_line.for_each(|byte| *byte = b' ');
}

/// The kind of the directive whose text after the `#` is `line`.
pub(super) fn conditional(line: &[u8]) -> Conditional {
    let name = line.trim_ascii_start();
    let end = name.iter().position(|byte| !byte.is_ascii_lowercase());
    match &name[..end.unwrap_or(name.len())] {
        b"if" | b"ifdef" | b"ifndef" => Conditional::If,
        b"elif" | b"elifdef" | b"elifndef" | b"else" => Conditional::Else,
        b"endif" => Conditional::End,
        _ => Conditional::No,
    }
}

/// The end of the directive that starts at `start`, before its line break. `code`
/// gets each part of the directive that is no comment.
pub(super) fn directive_end(
    text: &[u8],
    start: usize,
    mut code: impl FnMut(Range<usize>),
) -> usize {
    let (mut at, mut from) = (start, start);
    while let Some(&byte) = text.get(at) {
        let comment = match byte {
            b'\n' => break,
            b'/' => comment_end(text, at),
            _ => None,
        };
        at = match (byte, comment) {
            (_, Some(end)) => {
                code(from..at);
                from = end;
                end
            }
            (b'\\', _) => escape_end(text, at),
            (b'"' | b'\'', _) => quoted_end(text, at),
            _ => at + 1,
        };
    }
    let end = at.min(text.len());
    code(from..end);
    end
}

/// The end of the comment that starts at `at`, if one does. A line comment ends
/// before its line break.
pub(super) fn comment_end(text: &[u8], at: usize) -> Option<usize> {
    let rest = &text[at..];
    if rest.starts_with(b"//") {
        let line = rest.iter().position(|byte| *byte == b'\n');
        Some(at + line.unwrap_or(rest.len()))
    } else if rest.starts_with(b"/*") {
        let close = rest[2..].windows(2).position(|pair| pair == b"*/");
        Some(close.map_or(text.len(), |close| at + close + 4))
    } else {
        None
    }
}

/// The end of the string or character that starts with the quote at `at`. One
/// that its line does not close ends with the line, as an apostrophe in the text
/// of an `#error` does.
pub(super) fn quoted_end(text: &[u8], at: usize) -> usize {
    let quote = text[at];
    let mut end = at + 1;
    while let Some(&byte) = text.get(end) {
        match byte {
            b'\n' => return end,
            b'\\' => end = escape_end(text, end),
            _ if byte == quote => return end + 1,
            _ => end += 1,
        }
    }
    text.len()
}

/// The end of the backslash at `at` and what it escapes, which is the line break
/// of a joined line, too.
fn escape_end(text: &[u8], at: usize) -> usize {
    let is_line_break = text[at + 1..].starts_with(b"\r\n");
    at + if is_line_break { 3 } else { 2 }
}

pub(super) fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

/// The end of the name or number that starts at `start`, with the apostrophes
/// between the digits of a C++ number, and with the raw string of a C++ prefix
/// such as `R`.
pub(super) fn word_end(text: &[u8], start: usize) -> usize {
    let is_number = text[start].is_ascii_digit();
    let mut end = start;
    while let Some(&byte) = text.get(end) {
        let next = text.get(end + 1);
        let separates_digits =
            is_number && byte == b'\'' && next.is_some_and(u8::is_ascii_alphanumeric);
        if !is_word(byte) && !separates_digits {
            break;
        }
        end += 1;
    }
    let is_raw_prefix = matches!(&text[start..end], b"R" | b"LR" | b"uR" | b"UR" | b"u8R");
    if is_raw_prefix && text.get(end) == Some(&b'"') {
        return raw_string_end(text, end);
    }
    end
}

/// The end of the raw string `"delimiter( … )delimiter"` whose quote is at `at`.
fn raw_string_end(text: &[u8], at: usize) -> usize {
    let rest = &text[at + 1..];
    let Some(open) = rest.iter().take(17).position(|byte| *byte == b'(') else {
        return quoted_end(text, at);
    };
    let close = [&b")"[..], &rest[..open], &b"\""[..]].concat();
    let found = rest.windows(close.len()).position(|part| part == close);
    found.map_or(text.len(), |found| at + 1 + found + close.len())
}

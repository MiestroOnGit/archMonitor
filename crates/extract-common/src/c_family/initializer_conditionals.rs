//! `#if`, `#else`, and `#endif` lines between the elements of an initializer.
//!
//! The grammars read these lines at the top of a file, in a block, in a struct,
//! and in an enum, but not in `= { … }`. Behind `= {` an `#ifdef` makes the C
//! grammar give up the declaration and read each row of the table as a statement
//! with syntax errors, which takes more than ten times as long as the table
//! itself and nests the tree once per element. The frontends read such a file
//! with these lines blanked out, so they see the rows of every branch, as they do
//! for an `#if` elsewhere. Every line and column stays where it is, and so does
//! every comment.

use std::borrow::Cow;
use std::ops::Range;

/// The text with the conditional lines in its initializers replaced by spaces.
/// It is borrowed when there is no such line, which is so for most files.
pub fn without_initializer_conditionals(text: &str) -> Cow<'_, str> {
    let source = text.as_bytes();
    let lines = Scan::default().conditionals(source);
    if lines.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut bytes = source.to_vec();
    for line in lines {
        directive_end(source, line.start, |code| blank(&mut bytes[code]));
    }
    String::from_utf8(bytes).map_or(Cow::Borrowed(text), Cow::Owned)
}

fn blank(code: &mut [u8]) {
    let in_line = code
        .iter_mut()
        .filter(|byte| !matches!(byte, b'\n' | b'\r'));
    in_line.for_each(|byte| *byte = b' ');
}

/// What the scan needs to know about a piece of the text.
enum Piece {
    /// White space or a comment.
    Space,
    /// A preprocessor line, with the lines that a backslash joins to it.
    Directive(Conditional),
    Open,
    Close,
    /// Anything else, by its first byte.
    Code(u8),
}

#[derive(Clone, Copy)]
enum Conditional {
    If,
    Else,
    End,
    /// `#define`, `#include`, and the rest.
    No,
}

/// The significant piece before the current one.
#[derive(Clone, Copy, Default, PartialEq)]
enum Last {
    Assign,
    Open,
    Comma,
    #[default]
    Other,
}

#[derive(Clone, Copy)]
struct Brace {
    at: usize,
    is_initializer: bool,
}

/// An `#if` that waits for its `#endif`.
struct Group {
    /// The brace that the `#if` stands in.
    brace: Option<usize>,
    /// Whether that brace is an initializer and holds every line so far.
    is_inside: bool,
    lines: Vec<Range<usize>>,
    /// The open braces at the `#if`, where every branch starts.
    start: Vec<Brace>,
    /// The open braces behind the first branch, where the text goes on.
    first_end: Option<Vec<Brace>>,
}

#[derive(Default)]
struct Scan {
    at: usize,
    /// Whether only white space and comments came before on this line.
    at_line_start: bool,
    last: Last,
    braces: Vec<Brace>,
    groups: Vec<Group>,
    found: Vec<Range<usize>>,
    /// Whether a `}` came without its `{`.
    is_unbalanced: bool,
}

impl Scan {
    /// The conditional lines that stand directly in an initializer, each from its
    /// `#`. Braces that do not pair up leave no way to tell where an initializer
    /// ends, and give none.
    fn conditionals(mut self, text: &[u8]) -> Vec<Range<usize>> {
        self.at_line_start = true;
        if text.starts_with(b"\xEF\xBB\xBF") {
            self.at = 3;
        }
        while self.at < text.len() {
            let start = self.at;
            let piece = self.piece(text);
            self.record(piece, start);
        }
        if self.is_unbalanced || !self.braces.is_empty() {
            return Vec::new();
        }
        self.found
    }

    /// Reads the piece at `self.at` and moves behind it.
    fn piece(&mut self, text: &[u8]) -> Piece {
        let start = self.at;
        let byte = text[start];
        self.at = start + 1;
        let piece = match byte {
            b'\n' => {
                self.at_line_start = true;
                return Piece::Space;
            }
            // A backslash joins two lines.
            b' ' | b'\t' | b'\r' | b'\x0b' | b'\x0c' | b'\\' => return Piece::Space,
            b'/' => match comment_end(text, start) {
                Some(end) => {
                    self.at = end;
                    return Piece::Space;
                }
                None => Piece::Code(byte),
            },
            b'#' if self.at_line_start => {
                self.at = directive_end(text, start, |_| ());
                Piece::Directive(conditional(&text[start + 1..self.at]))
            }
            b'"' | b'\'' => {
                self.at = quoted_end(text, start);
                Piece::Code(byte)
            }
            b'{' => Piece::Open,
            b'}' => Piece::Close,
            _ if is_word(byte) => {
                self.at = word_end(text, start);
                Piece::Code(byte)
            }
            _ => Piece::Code(byte),
        };
        self.at_line_start = false;
        piece
    }

    fn record(&mut self, piece: Piece, start: usize) {
        self.last = match piece {
            Piece::Space => return,
            Piece::Directive(Conditional::No) => return,
            Piece::Directive(kind) => return self.directive(kind, start..self.at),
            Piece::Open => {
                self.open(start);
                Last::Open
            }
            Piece::Close => {
                self.is_unbalanced |= self.braces.pop().is_none();
                Last::Other
            }
            Piece::Code(b'=') => Last::Assign,
            Piece::Code(b',') => Last::Comma,
            Piece::Code(_) => Last::Other,
        };
    }

    /// `= {` starts an initializer, and so does a `{` at the start of an element
    /// of one. Any other brace inside, such as the body of a lambda, is code.
    fn open(&mut self, at: usize) {
        let in_initializer = self.braces.last().is_some_and(|it| it.is_initializer);
        let starts_element = matches!(self.last, Last::Open | Last::Comma);
        self.braces.push(Brace {
            at,
            is_initializer: self.last == Last::Assign || in_initializer && starts_element,
        });
    }

    /// The lines of a group are found when all of them stand in one initializer.
    /// A group that starts outside it or ends outside it decides more than which
    /// elements there are, and stays.
    fn directive(&mut self, kind: Conditional, line: Range<usize>) {
        let brace = self.braces.last().map(|brace| brace.at);
        if matches!(kind, Conditional::If) {
            self.groups.push(Group {
                brace,
                is_inside: self.braces.last().is_some_and(|it| it.is_initializer),
                lines: Vec::new(),
                start: self.braces.clone(),
                first_end: None,
            });
        }
        let Some(group) = self.groups.last_mut() else {
            return;
        };
        group.is_inside &= group.brace == brace;
        if group.is_inside {
            group.lines.push(line);
        }
        match kind {
            Conditional::If | Conditional::No => {}
            Conditional::Else => {
                let end = std::mem::replace(&mut self.braces, group.start.clone());
                group.first_end.get_or_insert(end);
            }
            Conditional::End => self.close_group(),
        }
    }

    /// The branches of a group stand for one another, so they often open the same
    /// block, as in `#if A`, `if (a) {`, `#else`, `if (b) {`, `#endif`. Only the
    /// braces of the first branch count behind the group.
    fn close_group(&mut self) {
        let Some(group) = self.groups.pop() else {
            return;
        };
        if let Some(first_end) = group.first_end {
            self.braces = first_end;
        }
        if group.is_inside {
            self.found.extend(group.lines);
        }
    }
}

/// The kind of the directive whose text after the `#` is `line`.
fn conditional(line: &[u8]) -> Conditional {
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
fn directive_end(text: &[u8], start: usize, mut code: impl FnMut(Range<usize>)) -> usize {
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
fn comment_end(text: &[u8], at: usize) -> Option<usize> {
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
fn quoted_end(text: &[u8], at: usize) -> usize {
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

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

/// The end of the name or number that starts at `start`, with the apostrophes
/// between the digits of a C++ number, and with the raw string of a C++ prefix
/// such as `R`.
fn word_end(text: &[u8], start: usize) -> usize {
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

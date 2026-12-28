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

use super::text::{
    blank, comment_end, conditional, directive_end, is_word, quoted_end, word_end, Conditional,
};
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

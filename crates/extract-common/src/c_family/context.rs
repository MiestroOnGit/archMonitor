//! What the braces of a C++ text hold.

use super::lexemes::{Kind, Lexeme};

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Context {
    /// The top of the file, a namespace, or an `extern "C"` block.
    Outer,
    /// The body of a class, struct, or union, with its name.
    Type(String),
    Enum,
    /// The body of a function, an initializer, and all inside them.
    Code,
}

/// The open braces at one point of the text.
#[derive(Default)]
pub(super) struct Contexts {
    open: Vec<Context>,
    /// For each open `#if`, the braces where its branches start, and those behind the
    /// first branch. The branches stand for one another, so only the first one counts.
    groups: Vec<(Vec<Context>, Option<Vec<Context>>)>,
}

/// Names that take arguments between `class` and the name of the type.
const ATTRIBUTES: &[&str] = &["__attribute__", "__declspec", "alignas"];

impl Contexts {
    pub(super) fn current(&self) -> &Context {
        self.open.last().unwrap_or(&Context::Outer)
    }

    /// Go over the last piece of `statement`. Returns whether a new statement starts
    /// behind it, where `starts` says so for the piece itself.
    pub(super) fn step(&mut self, text: &str, statement: &[Lexeme], starts: bool) -> bool {
        let Some((last, head)) = statement.split_last() else {
            return starts;
        };
        match last.kind {
            Kind::Sign(b'{') => self.open.push(opened_by(text, head)),
            Kind::Sign(b'}') => {
                self.open.pop();
            }
            Kind::Sign(b';') => {}
            Kind::Sign(b':') => return is_label(text, head),
            Kind::If => {
                self.groups.push((self.open.clone(), None));
                return starts;
            }
            Kind::Else => {
                if let Some((start, first_end)) = self.groups.last_mut() {
                    let end = std::mem::replace(&mut self.open, start.clone());
                    first_end.get_or_insert(end);
                }
                return starts;
            }
            Kind::EndIf => {
                if let Some((_, Some(first_end))) = self.groups.pop() {
                    self.open = first_end;
                }
                return starts;
            }
            _ => return false,
        }
        true
    }
}

/// Whether the statement before a `:` is an access specifier or a `case`.
fn is_label(text: &str, head: &[Lexeme]) -> bool {
    let first = head.first().map(|it| &text[it.range()]);
    match first {
        Some("public" | "protected" | "private" | "default") => head.len() == 1,
        Some("case") => true,
        _ => false,
    }
}

/// What a `{` behind `head` opens.
fn opened_by(text: &str, head: &[Lexeme]) -> Context {
    let word = |piece: &&Lexeme| &text[piece.range()];
    let outside = outside_brackets(text, head);
    let has = |name: &str| outside.iter().any(|piece| word(piece) == name);
    let is_extern = has("extern") && head.get(1).is_some_and(|it| it.kind == Kind::Text);
    if has("namespace") || is_extern {
        return Context::Outer;
    }
    if has("enum") {
        return Context::Enum;
    }
    let is_key = |piece: &&Lexeme| matches!(word(piece), "class" | "struct" | "union");
    let Some(key) = outside.iter().position(is_key) else {
        return Context::Code;
    };
    let bases = outside.iter().position(|it| it.is(b':'));
    let own = &outside[key + 1..bases.unwrap_or(outside.len()).max(key + 1)];
    // `struct Point make() {` is a function, and `struct Point p = {` a variable.
    if own.iter().any(|it| it.is(b'(') || it.is(b'=')) {
        return Context::Code;
    }
    let mut names = own.iter().filter(|it| it.kind == Kind::Word).map(word);
    let name = names.rfind(|name| *name != "final");
    Context::Type(name.unwrap_or_default().to_string())
}

/// The pieces that stand in no brackets. An open one stands for its pair, unless it
/// belongs to an attribute such as `alignas(8)`.
fn outside_brackets<'a>(text: &str, head: &'a [Lexeme]) -> Vec<&'a Lexeme> {
    let mut outside: Vec<&Lexeme> = Vec::new();
    let mut depth = 0;
    for piece in head {
        let is_open = piece.is(b'(') || piece.is(b'<') || piece.is(b'[');
        let is_close = piece.is(b')') || piece.is(b'>') || piece.is(b']');
        depth -= i32::from(is_close);
        if depth <= 0 && !is_close {
            let is_attribute = |it: &&Lexeme| ATTRIBUTES.contains(&&text[it.range()]);
            if !(is_open && outside.last().is_some_and(is_attribute)) {
                outside.push(piece);
            }
        }
        depth += i32::from(is_open);
    }
    outside
}

/// Whether a name is in capitals, as those of macros are. One letter is often the
/// parameter of a template.
pub(super) fn is_macro_name(name: &str) -> bool {
    name.len() > 1
        && name.starts_with(|ch: char| ch.is_ascii_uppercase())
        && name
            .bytes()
            .all(|it| it.is_ascii_uppercase() || it.is_ascii_digit() || it == b'_')
}

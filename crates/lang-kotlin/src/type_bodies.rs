//! The grammar gives up on a class when its last member and the closing brace
//! share a line, as in `class A { val x = 1 }`. A semicolon in place of the space
//! before that brace ends the member, and keeps lines and columns right.

use crate::tokens::{Token, Tokens};

/// The source with the last member of each such body ended by a semicolon.
pub(crate) fn end_last_members(source: &str) -> String {
    let mut bodies = Bodies {
        source,
        scopes: Vec::new(),
        ends: Vec::new(),
    };
    for (at, token) in Tokens::new(source) {
        match token {
            Token::Word(word) => bodies.word(at, word),
            Token::Template => bodies.scopes.push(Scope::default()),
            Token::Punctuation(byte) => bodies.punctuation(at, byte),
            Token::Text => {}
        }
    }
    let mut bytes = source.as_bytes().to_vec();
    for at in bodies.ends {
        bytes[at] = b';';
    }
    // Only spaces change, and only to another ASCII character.
    String::from_utf8(bytes).unwrap_or_else(|_| source.to_string())
}

struct Bodies<'a> {
    source: &'a str,
    scopes: Vec<Scope>,
    /// Spaces to replace.
    ends: Vec<usize>,
}

/// What one pair of braces holds, or the template of a string.
#[derive(Default)]
struct Scope {
    is_type_body: bool,
    parens: u32,
    /// The parenthesis depth of a `class`, `interface`, or `object` whose body may
    /// follow.
    header: Option<u32>,
}

impl Bodies<'_> {
    fn scope(&mut self) -> &mut Scope {
        if self.scopes.is_empty() {
            self.scopes.push(Scope::default());
        }
        let last = self.scopes.len() - 1;
        &mut self.scopes[last]
    }

    fn punctuation(&mut self, at: usize, byte: u8) {
        let scope = self.scope();
        match byte {
            b'(' => scope.parens += 1,
            b')' => {
                scope.parens = scope.parens.saturating_sub(1);
                if scope.header.is_some_and(|depth| depth > scope.parens) {
                    scope.header = None;
                }
            }
            b';' => scope.header = None,
            b'{' => {
                let is_type_body = scope.header == Some(scope.parens);
                if is_type_body {
                    scope.header = None;
                }
                self.scopes.push(Scope {
                    is_type_body,
                    ..Scope::default()
                });
            }
            b'}' => self.close(at),
            _ => {}
        }
    }

    fn close(&mut self, at: usize) {
        if self.scopes.pop().is_some_and(|scope| scope.is_type_body) {
            self.ends.extend(self.end_of_last_member(at));
        }
    }

    /// The space before the brace at `close`, when a member ends on its line.
    fn end_of_last_member(&self, close: usize) -> Option<usize> {
        let before = &self.source[..close];
        let line = &before[before.rfind('\n').map_or(0, |at| at + 1)..];
        let last = line.trim_end().chars().next_back()?;
        let has_space = line.ends_with([' ', '\t']);
        // A comment may end the line of the member: `val x = 1 /* one */ }`.
        (has_space && !matches!(last, '{' | ';')).then_some(close - 1)
    }

    fn word(&mut self, start: usize, word: &[u8]) {
        // `Order::class` is a value, and `this@object` a label.
        let previous = start.checked_sub(1).map(|at| self.source.as_bytes()[at]);
        if matches!(previous, Some(b':' | b'.' | b'@')) {
            return;
        }
        let scope = self.scope();
        match word {
            b"class" | b"interface" | b"object" => scope.header = Some(scope.parens),
            // The next member, after a type without a body.
            b"fun" | b"val" | b"var" | b"init" if scope.header == Some(scope.parens) => {
                scope.header = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::end_last_members;

    #[test]
    fn the_last_member_on_the_line_of_the_brace_is_ended() {
        for (source, expected) in [
            ("class A { val x = 1 }", "class A { val x = 1;}"),
            ("class A {\n  val x = 1 }\n", "class A {\n  val x = 1;}\n"),
            (
                "class A { companion object { class B } }",
                "class A { companion object { class B;};}",
            ),
            (
                "class A(val f: () -> Int = { 1 }) : P { init { f() } }",
                "class A(val f: () -> Int = { 1 }) : P { init { f() };}",
            ),
            (
                "class A { val s = \"} ${ if (b) { 1 } else 2 } \" }",
                "class A { val s = \"} ${ if (b) { 1 } else 2 } \";}",
            ),
            (
                "val o = f(object : P { val x = '}' })",
                "val o = f(object : P { val x = '}';})",
            ),
            (
                "class É { val `}` = \"\"\"a\"}\"\"\" /* } /* } */ */ }",
                "class É { val `}` = \"\"\"a\"}\"\"\" /* } /* } */ */;}",
            ),
        ] {
            assert_eq!(end_last_members(source), expected);
        }
    }

    #[test]
    fn other_code_stays() {
        for source in [
            "class A { }",
            "class A {\n    val x = 1\n}\n",
            "class A { val x = 1; }",
            "fun f() { g() }",
            "class A\nfun f() { g() }",
            "val k = A::class\nval f = run { 1 }",
            "// class A { val x = 1 }\n",
            "val s = \"class A { val x = 1 }\"",
            "} class",
            "\"${",
            "'",
        ] {
            assert_eq!(end_last_members(source), source);
        }
    }
}

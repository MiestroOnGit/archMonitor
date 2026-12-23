//! The grammar gives up on a class when its last member and the closing brace
//! share a line, as in `class A { val x = 1 }`. A semicolon in place of the space
//! before that brace ends the member, and keeps lines and columns right.

/// The source with the last member of each such body ended by a semicolon.
pub(crate) fn end_last_members(source: &str) -> String {
    let mut scanner = Scanner::new(source);
    while scanner.at < scanner.bytes.len() {
        scanner.step();
    }
    let mut bytes = source.as_bytes().to_vec();
    for at in scanner.ends {
        bytes[at] = b';';
    }
    // Only spaces change, and only to another ASCII character.
    String::from_utf8(bytes).unwrap_or_else(|_| source.to_string())
}

struct Scanner<'a> {
    source: &'a str,
    bytes: &'a [u8],
    at: usize,
    scopes: Vec<Scope>,
    /// Spaces to replace.
    ends: Vec<usize>,
}

/// What one pair of braces holds.
struct Scope {
    kind: ScopeKind,
    parens: u32,
    /// The parenthesis depth of a `class`, `interface`, or `object` whose body may
    /// follow.
    header: Option<u32>,
}

#[derive(Clone, Copy, PartialEq)]
enum ScopeKind {
    TypeBody,
    Other,
    /// `${ … }` in a string that three quotes close, or one.
    Template {
        raw: bool,
    },
}

impl Scope {
    fn new(kind: ScopeKind) -> Self {
        Self {
            kind,
            parens: 0,
            header: None,
        }
    }
}

impl<'a> Scanner<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            bytes: source.as_bytes(),
            at: 0,
            scopes: vec![Scope::new(ScopeKind::Other)],
            ends: Vec::new(),
        }
    }

    fn step(&mut self) {
        let rest = &self.bytes[self.at..];
        match rest[0] {
            _ if rest.starts_with(b"//") => self.skip_line(),
            _ if rest.starts_with(b"/*") => self.skip_block_comment(),
            _ if rest.starts_with(b"\"\"\"") => {
                self.at += 3;
                self.skip_string(true);
            }
            b'"' => {
                self.at += 1;
                self.skip_string(false);
            }
            b'\'' => self.skip_quoted(b'\''),
            b'`' => self.skip_quoted(b'`'),
            byte if is_word(byte) => self.word(),
            byte => {
                self.punctuation(byte);
            }
        }
    }

    fn scope(&mut self) -> &mut Scope {
        if self.scopes.is_empty() {
            self.scopes.push(Scope::new(ScopeKind::Other));
        }
        let last = self.scopes.len() - 1;
        &mut self.scopes[last]
    }

    fn punctuation(&mut self, byte: u8) {
        let at = self.at;
        self.at += 1;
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
                let is_body = scope.header == Some(scope.parens);
                if is_body {
                    scope.header = None;
                }
                let kind = if is_body {
                    ScopeKind::TypeBody
                } else {
                    ScopeKind::Other
                };
                self.scopes.push(Scope::new(kind));
            }
            b'}' => self.close(at),
            _ => {}
        }
    }

    fn close(&mut self, at: usize) {
        let kind = self.scopes.pop().map(|scope| scope.kind);
        match kind {
            Some(ScopeKind::TypeBody) => self.ends.extend(self.end_of_last_member(at)),
            Some(ScopeKind::Template { raw }) => self.skip_string(raw),
            _ => {}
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

    fn word(&mut self) {
        let start = self.at;
        while self.bytes.get(self.at).copied().is_some_and(is_word) {
            self.at += 1;
        }
        // `Order::class` is a value, and `this@object` a label.
        let previous = start.checked_sub(1).map(|at| self.bytes[at]);
        if matches!(previous, Some(b':' | b'.' | b'@')) {
            return;
        }
        let word = &self.bytes[start..self.at];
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

    fn skip_line(&mut self) {
        while self.at < self.bytes.len() && self.bytes[self.at] != b'\n' {
            self.at += 1;
        }
    }

    /// Kotlin block comments nest.
    fn skip_block_comment(&mut self) {
        let mut depth = 0;
        while self.at < self.bytes.len() {
            let rest = &self.bytes[self.at..];
            let (change, width) = match rest {
                [b'/', b'*', ..] => (1, 2),
                [b'*', b'/', ..] => (-1, 2),
                _ => (0, 1),
            };
            depth += change;
            self.at += width;
            if depth == 0 {
                return;
            }
        }
    }

    /// A character or a name in backticks. Neither spans lines.
    fn skip_quoted(&mut self, quote: u8) {
        self.at += 1;
        while let Some(&byte) = self.bytes.get(self.at) {
            self.at += if byte == b'\\' && quote == b'\'' {
                2
            } else {
                1
            };
            if byte == quote || byte == b'\n' {
                return;
            }
        }
    }

    /// The rest of a string, up to its end or to the code of a template.
    fn skip_string(&mut self, raw: bool) {
        while self.at < self.bytes.len() {
            let rest = &self.bytes[self.at..];
            if rest.starts_with(b"${") {
                self.at += 2;
                self.scopes.push(Scope::new(ScopeKind::Template { raw }));
                return;
            }
            if raw && rest.starts_with(b"\"\"\"") {
                // `""""` ends with a quote that belongs to the text.
                self.at += rest.iter().take_while(|byte| **byte == b'"').count();
                return;
            }
            self.at += if !raw && rest[0] == b'\\' { 2 } else { 1 };
            if !raw && matches!(rest[0], b'"' | b'\n') {
                return;
            }
        }
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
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

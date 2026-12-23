//! Kotlin source as its words and punctuation. Comments, strings, characters,
//! and names in backticks hold no code, apart from the templates of a string.

pub(crate) enum Token<'a> {
    Word(&'a [u8]),
    /// The start of a string, a character, or a name in backticks.
    Text,
    /// `${` in a string. Code follows, up to the `}` that closes the template.
    Template,
    /// Any other byte of code, blanks and line breaks among them.
    Punctuation(u8),
}

/// The tokens of a source, each with the offset of its first byte.
pub(crate) struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
    /// For each open brace, the string that goes on after it: raw or not.
    braces: Vec<Option<bool>>,
    /// The string that the last token opened or went back into: raw or not.
    string: Option<bool>,
}

impl<'a> Tokens<'a> {
    pub(crate) fn new(source: &'a str) -> Self {
        Self {
            bytes: source.as_bytes(),
            at: 0,
            braces: Vec::new(),
            string: None,
        }
    }

    fn token(&mut self, rest: &'a [u8]) -> Token<'a> {
        match rest[0] {
            b'"' => {
                let raw = rest.starts_with(b"\"\"\"");
                self.at += if raw { 3 } else { 1 };
                self.string = Some(raw);
                Token::Text
            }
            quote @ (b'\'' | b'`') => {
                self.skip_quoted(quote);
                Token::Text
            }
            byte if is_word(byte) => {
                let length = rest.iter().take_while(|byte| is_word(**byte)).count();
                self.at += length;
                Token::Word(&rest[..length])
            }
            byte => {
                self.at += 1;
                match byte {
                    b'{' => self.braces.push(None),
                    b'}' => self.string = self.braces.pop().flatten(),
                    _ => {}
                }
                Token::Punctuation(byte)
            }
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

    /// Skip the rest of a string. Stops early at a template, and returns where it
    /// starts.
    fn skip_string(&mut self, raw: bool) -> Option<usize> {
        while self.at < self.bytes.len() {
            let rest = &self.bytes[self.at..];
            if rest.starts_with(b"${") {
                self.at += 2;
                self.braces.push(Some(raw));
                return Some(self.at - 2);
            }
            if raw && rest.starts_with(b"\"\"\"") {
                // `""""` ends with a quote that belongs to the text.
                self.at += rest.iter().take_while(|byte| **byte == b'"').count();
                return None;
            }
            self.at += if !raw && rest[0] == b'\\' { 2 } else { 1 };
            if !raw && matches!(rest[0], b'"' | b'\n') {
                return None;
            }
        }
        None
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = (usize, Token<'a>);

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let template = self.string.take().and_then(|raw| self.skip_string(raw));
            if let Some(at) = template {
                return Some((at, Token::Template));
            }
            let at = self.at;
            let rest = self.bytes.get(at..).filter(|rest| !rest.is_empty())?;
            if rest.starts_with(b"//") {
                self.skip_line();
            } else if rest.starts_with(b"/*") {
                self.skip_block_comment();
            } else {
                return Some((at, self.token(rest)));
            }
        }
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_' || !byte.is_ascii()
}

#[cfg(test)]
mod tests {
    use super::{Token, Tokens};

    /// The code of a source: `"` for a text and `$` for a template.
    fn code(source: &str) -> String {
        let shown = |(at, token)| match token {
            Token::Word(word) => {
                assert_eq!(&source.as_bytes()[at..at + word.len()], word);
                String::from_utf8_lossy(word).into_owned()
            }
            Token::Text => "\"".to_string(),
            Token::Template => "$".to_string(),
            Token::Punctuation(byte) => char::from(byte).to_string(),
        };
        Tokens::new(source).map(shown).collect()
    }

    #[test]
    fn comments_and_texts_hold_no_code() {
        for (source, expected) in [
            ("a /* b /* c */ d */ e // f\ng", "a  e \ng"),
            (
                "val größe = 'x' + `a b` + '\\''",
                "val größe = \" + \" + \"",
            ),
            ("f(\"a } \\\" b\") { c }", "f(\") { c }"),
            ("\"a ${b { \"${c}\" }} d\" e", "\"$b { \"$c} }} e"),
            ("\"\"\"a \" ${b} \\\"\"\"\" c", "\"$b} c"),
            ("\"a\nb", "\"b"),
            ("} a", "} a"),
        ] {
            assert_eq!(code(source), expected);
        }
    }

    #[test]
    fn text_without_an_end_is_read() {
        for source in ["\"", "\"\"\"", "'", "'\\", "`", "/*", "\"${", "\"\\", "é"] {
            assert!(Tokens::new(source).count() <= source.len(), "{source}");
        }
    }
}

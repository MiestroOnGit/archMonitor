//! One directory name of a glob, read as the `glob` crate that Cargo uses reads it.

/// A part of a pattern that stands for one character, or for any run of them.
enum Token {
    /// `*`
    Run,
    /// `?`
    Any,
    Char(char),
    /// `[a-c]`, or `[!a-c]` when `negated`.
    Set {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
}

impl Token {
    fn fits(&self, ch: char) -> bool {
        match self {
            Token::Run | Token::Any => true,
            Token::Char(expected) => *expected == ch,
            Token::Set { ranges, negated } => {
                let mut ranges = ranges.iter();
                ranges.any(|(low, high)| (*low..=*high).contains(&ch)) != *negated
            }
        }
    }
}

/// The pattern for one directory name, such as `shop-*`.
pub(super) struct NamePattern {
    tokens: Vec<Token>,
}

impl NamePattern {
    /// `None` for a name without `*`, `?`, or `[`, which stands for itself.
    pub(super) fn parse(part: &str) -> Option<Self> {
        if !part.contains(['*', '?', '[']) {
            return None;
        }
        let chars: Vec<char> = part.chars().collect();
        let mut tokens = Vec::new();
        let mut at = 0;
        while at < chars.len() {
            let (token, next) = match chars[at] {
                '*' => (Token::Run, at + 1),
                '?' => (Token::Any, at + 1),
                // Cargo rejects a `[` that nothing closes. Here it stands for itself.
                '[' => set_at(&chars, at).unwrap_or((Token::Char('['), at + 1)),
                other => (Token::Char(other), at + 1),
            };
            tokens.push(token);
            at = next;
        }
        Some(Self { tokens })
    }

    pub(super) fn matches(&self, name: &str) -> bool {
        let name: Vec<char> = name.chars().collect();
        let (mut token, mut at) = (0, 0);
        // The token after the last `*`, and how much of the name that `*` took.
        let mut retry: Option<(usize, usize)> = None;
        while at < name.len() {
            let current = self.tokens.get(token);
            if matches!(current, Some(Token::Run)) {
                token += 1;
                retry = Some((token, at));
            } else if current.is_some_and(|it| it.fits(name[at])) {
                token += 1;
                at += 1;
            } else if let Some((after_run, taken)) = retry {
                // Let the `*` take one more character and try the rest again.
                (token, at) = (after_run, taken + 1);
                retry = Some((after_run, taken + 1));
            } else {
                return false;
            }
        }
        let rest = &self.tokens[token..];
        rest.iter().all(|token| matches!(token, Token::Run))
    }
}

/// The set that opens at `chars[open]`, and the index after its `]`.
fn set_at(chars: &[char], open: usize) -> Option<(Token, usize)> {
    let negated = chars.get(open + 1) == Some(&'!');
    let start = open + 1 + usize::from(negated);
    // A `]` right after the opening is a member of the set, as in `[]]`.
    let close = (start + 1..chars.len()).find(|at| chars[*at] == ']')?;
    let set = &chars[start..close];
    let mut ranges = Vec::new();
    let mut at = 0;
    while at < set.len() {
        let is_range = at + 2 < set.len() && set[at + 1] == '-';
        let high = if is_range { at + 2 } else { at };
        ranges.push((set[at], set[high]));
        at = high + 1;
    }
    Some((Token::Set { ranges, negated }, close + 1))
}

#[cfg(test)]
mod tests {
    use super::NamePattern;

    fn matches(pattern: &str, name: &str) -> bool {
        let pattern = NamePattern::parse(pattern).expect("a pattern");
        pattern.matches(name)
    }

    #[test]
    fn a_star_is_any_run_of_characters() {
        for (pattern, name) in [
            ("*", "api"),
            ("*", ".hidden"),
            ("shop-*", "shop-api"),
            ("shop-*", "shop-"),
            ("*-db", "shop-db"),
            ("*-db", "a-db-db"),
            ("s*p-*i", "shop-api"),
            ("a**b", "ab"),
        ] {
            assert!(matches(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("shop-*", "shop"),
            ("shop-*", "xshop-api"),
            ("*-db", "shop-dbx"),
            ("s*p-*i", "shop-apis"),
        ] {
            assert!(!matches(pattern, name), "{pattern} {name}");
        }
    }

    #[test]
    fn a_question_mark_is_one_character() {
        assert!(matches("c?", "c1"));
        assert!(matches("?-?", "a-b"));
        assert!(!matches("c?", "c"));
        assert!(!matches("c?", "c12"));
    }

    #[test]
    fn brackets_hold_a_set_of_characters() {
        for (pattern, name) in [
            ("c[12]", "c2"),
            ("v[0-9]", "v7"),
            ("v[a-cx]", "vx"),
            ("v[!0-9]", "vx"),
            ("a[]]b", "a]b"),
            ("a[*]b", "a*b"),
            ("a[b-]", "a-"),
            ("a[", "a["),
        ] {
            assert!(matches(pattern, name), "{pattern} {name}");
        }
        for (pattern, name) in [
            ("c[12]", "c3"),
            ("c[12]", "c12"),
            ("v[0-9]", "vx"),
            ("v[!0-9]", "v7"),
            ("a[*]b", "axb"),
        ] {
            assert!(!matches(pattern, name), "{pattern} {name}");
        }
    }

    #[test]
    fn a_plain_name_is_no_pattern() {
        assert!(NamePattern::parse("shop-api").is_none());
        assert!(NamePattern::parse("{a,b}").is_none());
    }
}

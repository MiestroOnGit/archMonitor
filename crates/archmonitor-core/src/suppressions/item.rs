//! Finds the code that a comment on a line of its own stands above.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

/// The lines from the one after `line` to the first line of the item there. The
/// item may begin with decorators, attributes, or a `template<…>` line, and
/// frontends differ in which of these lines they report. `comments` are lines
/// that hold only a comment.
pub(super) fn lines_of_next_item(
    source: &str,
    line: u32,
    comments: &BTreeSet<u32>,
) -> RangeInclusive<u32> {
    let mut first = line + 1;
    while comments.contains(&first) {
        first += 1;
    }
    let mut cursor = Cursor {
        source,
        at: line_start(source, first),
        line: first,
    };
    while cursor.skip_attribute() {
        cursor.skip_blank(comments);
    }
    first..=cursor.line
}

fn line_start(source: &str, line: u32) -> usize {
    let lines = source.split_inclusive('\n').take(line as usize - 1);
    lines.map(str::len).sum()
}

struct Cursor<'a> {
    source: &'a str,
    at: usize,
    line: u32,
}

impl Cursor<'_> {
    fn rest(&self) -> &str {
        &self.source[self.at..]
    }

    fn advance(&mut self, bytes: usize) {
        let passed = &self.source[self.at..self.at + bytes];
        self.line += passed.matches('\n').count() as u32;
        self.at += bytes;
    }

    fn skip_blank(&mut self, comments: &BTreeSet<u32>) {
        let blank = self.rest().len() - self.rest().trim_start().len();
        self.advance(blank);
        while comments.contains(&self.line) {
            let rest_of_line = self
                .rest()
                .find('\n')
                .map_or(self.rest().len(), |end| end + 1);
            if rest_of_line == 0 {
                return;
            }
            self.advance(rest_of_line);
        }
    }

    /// Skip one decorator, attribute, or template line. False at anything else.
    fn skip_attribute(&mut self) -> bool {
        let indent = self.rest().len() - self.rest().trim_start_matches([' ', '\t']).len();
        let text = &self.rest()[indent..];
        let name = |text: &str| {
            text.find(|ch: char| !(ch.is_alphanumeric() || "_.:@$".contains(ch)))
                .unwrap_or(text.len())
        };
        let length = if text.starts_with('@') && !text.starts_with("@interface") {
            let name = name(text);
            name + bracketed(&text[name..], '(')
        } else if text.starts_with("#[") || text.starts_with("#![") {
            let open = text.find('[').unwrap_or_default();
            open + bracketed(&text[open..], '[')
        } else if text.starts_with('[') {
            bracketed(text, '[')
        } else if let Some(parameters) = text.strip_prefix("template") {
            let blank = parameters.len() - parameters.trim_start().len();
            "template".len() + blank + bracketed(parameters.trim_start(), '<')
        } else {
            0
        };
        if length == 0 {
            return false;
        }
        self.advance(indent + length);
        true
    }
}

/// Length of a balanced group at the start of `text`, or 0 when it does not
/// start with `open`.
fn bracketed(text: &str, open: char) -> usize {
    let close = match open {
        '(' => ')',
        '[' => ']',
        _ => '>',
    };
    let mut depth = 0;
    let mut quote = None;
    for (index, ch) in text.char_indices() {
        match quote {
            Some(end) if ch == end => quote = None,
            Some(_) => {}
            None if ch == '"' || ch == '`' => quote = Some(ch),
            None if ch == open => depth += 1,
            None if ch == close => depth -= 1,
            None => {}
        }
        if depth == 0 {
            return if index == 0 { 0 } else { index + ch.len_utf8() };
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::lines_of_next_item;
    use std::collections::BTreeSet;

    #[test]
    fn attributes_belong_to_the_item_below_them() {
        for (source, last) in [
            ("//\nclass A {}\n", 2),
            ("//\n@Dec() foo() {}\n", 2),
            ("//\n@functools.cache\ndef f():\n", 3),
            ("//\n@Component({\n  a: \")\",\n})\n@Other\nclass A {}\n", 6),
            ("//\n#[inline]\n#[cfg(test)]\nfn f() {}\n", 4),
            ("//\n[Obsolete(\"]\")] [Other]\npublic void F() {}\n", 3),
            ("//\ntemplate <typename T, List<int> L>\nvoid f() {}\n", 3),
            ("//\n@interface Name {}\n", 2),
            ("//\n\n\nclass A {}\n", 2),
            ("//", 2),
        ] {
            let lines = lines_of_next_item(source, 1, &BTreeSet::from([1]));
            assert_eq!(lines, 2..=last, "{source}");
        }
    }

    #[test]
    fn other_comments_are_passed() {
        let source = "//\n//\n@Dec\n//\nclass A {}\n";
        assert_eq!(
            lines_of_next_item(source, 1, &BTreeSet::from([1, 2, 4])),
            3..=5
        );
    }
}

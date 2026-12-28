//! What the macros of a project do with the names that they get.
//!
//! No tree shows that. `Visit##kind` puts a name together, and `logger->call` in a macro
//! gives a call that it gets another receiver.

use std::collections::{HashMap, HashSet};

/// The parts between each `##`, with `None` for what the macro gets as an argument.
type Parts<'a> = Vec<Option<&'a str>>;

/// What the macros of all files do.
#[derive(Default)]
pub(super) struct Macros<'a> {
    joins: HashSet<Parts<'a>>,
    /// The macros that put a receiver in front of an argument, by the number of that one.
    receivers: HashMap<&'a str, HashSet<usize>>,
}

/// Names in the order of their start and in that of their end.
pub(super) struct Names<'a> {
    by_start: Vec<&'a str>,
    by_end: Vec<(String, &'a str)>,
}

impl<'a> Names<'a> {
    pub(super) fn new(names: &HashSet<&'a str>) -> Self {
        let mut by_start: Vec<&str> = names.iter().copied().collect();
        by_start.sort_unstable();
        let backwards = |name: &str| name.chars().rev().collect();
        let mut by_end: Vec<_> = names.iter().map(|name| (backwards(name), *name)).collect();
        by_end.sort_unstable();
        Self { by_start, by_end }
    }

    fn with_start<'s>(&'s self, start: &'s str) -> impl Iterator<Item = &'a str> + 's {
        let first = self.by_start.partition_point(|name| *name < start);
        let names = self.by_start[first..].iter().copied();
        names.take_while(move |name| name.starts_with(start))
    }

    fn with_end(&self, end: &str) -> impl Iterator<Item = &'a str> + '_ {
        let end: String = end.chars().rev().collect();
        let first = self
            .by_end
            .partition_point(|(name, _)| name.as_str() < end.as_str());
        let names = self.by_end[first..].iter();
        let names = names.take_while(move |(name, _)| name.starts_with(&end));
        names.map(|(_, name)| *name)
    }

    /// The names with the start and the end of `parts`, each with what is between them.
    fn around<'s>(&'s self, parts: &Parts<'s>) -> impl Iterator<Item = (&'a str, &'a str)> + 's {
        let start = parts[0].unwrap_or("");
        let end = parts[parts.len() - 1].unwrap_or("");
        let candidates: Vec<&str> = match start {
            "" if !end.is_empty() => self.with_end(end).collect(),
            _ => self.with_start(start).collect(),
        };
        candidates.into_iter().filter_map(move |name| {
            let rest = name.strip_prefix(start)?.strip_suffix(end)?;
            (!rest.is_empty()).then_some((name, rest))
        })
    }
}

impl<'a> Macros<'a> {
    pub(super) fn add(&mut self, source: &'a str) {
        for definition in definitions(source) {
            self.joins.extend(definition.joins());
            let given = definition.arguments_with_receiver();
            if !given.is_empty() {
                let known = self.receivers.entry(definition.name).or_default();
                known.extend(given);
            }
        }
    }

    pub(super) fn extend(mut self, other: Self) -> Self {
        self.joins.extend(other.joins);
        for (name, given) in other.receivers {
            self.receivers.entry(name).or_default().extend(given);
        }
        self
    }

    /// The names that the macros can put together, by the word that they need as an
    /// argument for it, and those that need several.
    pub(super) fn joined<'n>(
        &self,
        names: &Names<'n>,
    ) -> (HashMap<&'n str, Vec<&'n str>>, HashSet<&'n str>) {
        let mut by_word: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut others = HashSet::new();
        let joins = self.joins.iter();
        let found = joins.flat_map(|parts| names.around(parts).map(move |it| (parts, it)));
        for (parts, (name, rest)) in found {
            if parts.iter().filter(|part| part.is_none()).count() == 1 {
                by_word.entry(rest).or_default().push(name);
            } else if has_parts(rest, &parts[1..parts.len() - 1]) {
                others.insert(name);
            }
        }
        (by_word, others)
    }

    /// The names in `source` that a macro calls on a receiver.
    pub(super) fn names_with_receiver(&self, source: &'a str) -> Vec<&'a str> {
        let mut names = Vec::new();
        if self.receivers.is_empty() {
            return names;
        }
        for word in words(source) {
            if let Some(given) = self.receivers.get(word) {
                let end = word.as_ptr() as usize - source.as_ptr() as usize + word.len();
                let starts = arguments(&source[end..]).into_iter().enumerate();
                let starts = starts.filter(|(number, _)| given.contains(number));
                names.extend(starts.map(|(_, start)| start));
            }
        }
        names
    }
}

/// Whether the known ones of these parts are in the text, one after the other.
fn has_parts(mut text: &str, parts: &[Option<&str>]) -> bool {
    parts.iter().flatten().all(|part| {
        let after = text.split_once(part).map(|(_, after)| after);
        text = after.unwrap_or("");
        after.is_some()
    })
}

/// The word at the start of each argument, for a call whose `(` comes next.
fn arguments(source: &str) -> Vec<&str> {
    let Some(source) = source.trim_start().strip_prefix('(') else {
        return Vec::new();
    };
    let mut starts = vec![0];
    let mut depth = 0;
    for (at, sign) in source.char_indices() {
        match sign {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => break,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => starts.push(at + 1),
            _ => {}
        }
    }
    let starts = starts
        .into_iter()
        .map(|start| source[start..].trim_start_matches(is_space));
    starts.map(first_word).collect()
}

struct Definition<'a> {
    name: &'a str,
    parameters: Vec<&'a str>,
    body: &'a str,
}

/// Each `#define`, with the lines that a `\` adds.
fn definitions(source: &str) -> impl Iterator<Item = Definition<'_>> {
    let mut lines = source.split_inclusive('\n');
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at;
        for line in lines.by_ref() {
            at += line.len();
            if !line.trim_end().ends_with('\\') {
                break;
            }
        }
        (at > start).then(|| &source[start..at])
    })
    .filter_map(|line| {
        let directive = line.trim_start().strip_prefix('#')?;
        let rest = directive.trim_start().strip_prefix("define")?.trim_start();
        let name = first_word(rest);
        let rest = &rest[name.len()..];
        let list = rest.strip_prefix('(').and_then(|it| it.split_once(')'));
        let (list, body) = list.unwrap_or(("", rest));
        Some(Definition {
            name,
            parameters: words(list).collect(),
            body,
        })
    })
}

impl<'a> Definition<'a> {
    /// The number of the parameter with this name. The one of `...` is behind all others.
    fn parameter(&self, name: &str) -> Option<usize> {
        let number = self.parameters.iter().position(|it| *it == name);
        number.or_else(|| (name == "__VA_ARGS__").then_some(self.parameters.len()))
    }

    /// The names that the macro puts together from an argument and a part that it knows.
    fn joins(&self) -> Vec<Parts<'a>> {
        let mut joins: Vec<Parts<'_>> = Vec::new();
        let part = |text: &'a str| match self.parameter(text) {
            Some(_) => None,
            None => Some(text),
        };
        let mut open = false;
        let mut pieces = self.body.split("##").peekable();
        while let Some(piece) = pieces.next() {
            let piece = piece.trim_matches(is_space);
            let is_last = pieces.peek().is_none();
            if open {
                let parts = joins.last_mut().expect("a join is open");
                parts.push(part(first_word(piece)));
                // Another `##` may come right behind the word.
                open = !is_last && !piece.is_empty() && piece.chars().all(is_word);
            }
            if !open && !is_last {
                joins.push(vec![part(last_word(piece))]);
                open = true;
            }
        }
        joins.retain(|parts| {
            let has_letter = |part: &&str| part.contains(char::is_alphanumeric);
            let is_whole = !parts.contains(&Some(""));
            is_whole && parts.contains(&None) && parts.iter().flatten().any(has_letter)
        });
        joins
    }

    /// The numbers of the arguments behind a `.`, `->`, or `::`.
    fn arguments_with_receiver(&self) -> Vec<usize> {
        if self.parameters.is_empty() && !self.body.contains("__VA_ARGS__") {
            return Vec::new();
        }
        let found = words(self.body).filter(|word| {
            let start = word.as_ptr() as usize - self.body.as_ptr() as usize;
            let before = self.body[..start].trim_end_matches(is_space);
            let is_member = before.ends_with("->") || before.ends_with("::");
            // `...` is no access to a member.
            is_member || before.ends_with('.') && !before.ends_with("..")
        });
        found.filter_map(|word| self.parameter(word)).collect()
    }
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// A `\` ends a line that goes on.
fn is_space(ch: char) -> bool {
    ch.is_whitespace() || ch == '\\'
}

fn first_word(text: &str) -> &str {
    let end = text.find(|ch| !is_word(ch));
    &text[..end.unwrap_or(text.len())]
}

fn last_word(text: &str) -> &str {
    &text[text.trim_end_matches(is_word).len()..]
}

pub(super) fn words(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|ch| !is_word(ch));
    words.filter(|word| !word.is_empty())
}

/// The words between `class` and the body of each class. The grammar cannot read each head
/// that has a macro.
pub(super) fn class_heads(source: &str) -> impl Iterator<Item = &str> {
    let starts = words(source).filter(|word| matches!(*word, "class" | "struct" | "union"));
    starts.flat_map(move |keyword| {
        let start = keyword.as_ptr() as usize - source.as_ptr() as usize + keyword.len();
        let rest = &source[start..];
        let end = rest.find(['{', ':', ';', '<', '>', '=', ',', '*', '&']);
        let head = end.filter(|end| rest[*end..].starts_with(['{', ':', '<']));
        words(&rest[..head.unwrap_or(0)])
    })
}

#[cfg(test)]
mod tests {
    use super::{class_heads, definitions, Macros, Names, Parts};
    use std::collections::HashSet;

    fn joins(source: &str) -> Vec<Parts<'_>> {
        definitions(source).flat_map(|it| it.joins()).collect()
    }

    #[test]
    fn a_join_has_the_text_around_each_argument() {
        let source = "#define A(x) f(a_##x, x ## _b)\n#  define B(x, y) a_##x##_##y();\n";
        let expected = [
            vec![Some("a_"), None],
            vec![None, Some("_b")],
            vec![Some("a_"), None, Some("_"), None],
        ];
        assert_eq!(joins(source), expected);
    }

    #[test]
    fn a_join_may_go_over_lines() {
        let source = "#define A(x) \\\n  a_ ## \\\n  x\nint b_##x;\n";
        assert_eq!(joins(source), [vec![Some("a_"), None]]);
    }

    #[test]
    fn a_join_without_a_known_part_says_nothing() {
        let source = "#define A(x, y) x##y\n#define B(...) f(0, ##__VA_ARGS__)\n#define C a##b\n";
        assert!(joins(source).is_empty());
    }

    #[test]
    fn a_join_finds_the_names_that_it_can_make() {
        let mut macros = Macros::default();
        macros.add("#define A(x) get_##x x##_run\n#define B(x, y) from_##x##_to_##y\n");
        let names = ["get_a", "get_", "target", "a_run", "from_a_to_b", "from_a"];
        let (by_word, others) = macros.joined(&Names::new(&HashSet::from(names)));
        assert_eq!(by_word["a"].len(), 2);
        assert_eq!(by_word.len(), 1);
        assert_eq!(others, HashSet::from(["from_a_to_b"]));
    }

    #[test]
    fn the_head_of_a_class_ends_at_its_body() {
        let source = "class QLabel;\nclass API(1) Cart final : public Base {};\nstruct shop *a;";
        let found: Vec<&str> = class_heads(source).collect();
        assert_eq!(found, ["API", "1", "Cart", "final"]);
    }

    #[test]
    fn a_macro_may_have_the_receiver() {
        let mut macros = Macros::default();
        macros.add("#define LOG(on, call) if (on) logger->call\n#define F(x, ...) a.__VA_ARGS__\n");
        macros.add("#define G(x) f(x, 1.0, ...)\n");
        let source = "LOG(is_on(), Event(1, 2)); F(a, Run()); G(Stop()); LOG";
        assert_eq!(macros.names_with_receiver(source), ["Event", "Run"]);
    }
}

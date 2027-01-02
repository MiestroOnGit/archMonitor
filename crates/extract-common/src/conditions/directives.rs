use super::expression;
use crate::{parse_source, Language};
use archmonitor_plugin_api::{BuildRegion, Condition, SourceFile};
use std::collections::BTreeMap;

#[derive(Default)]
struct Chain {
    start: usize,
    taken: Vec<Condition>,
    current: Option<Condition>,
}

impl Chain {
    fn finish(self, end: usize) -> BuildRegion {
        let mut terms = vec![Condition::Any(self.taken).inverted()];
        terms.extend(self.current);
        BuildRegion {
            range: self.start..end,
            condition: Condition::All(terms),
        }
    }
}

#[derive(Default)]
struct Directives {
    stack: Vec<Chain>,
    masked: Vec<BuildRegion>,
    definitions: BTreeMap<String, Option<bool>>,
}

impl Directives {
    fn visit(&mut self, span: std::ops::Range<usize>, key: &str, text: &str) {
        match key {
            "if" | "ifdef" | "ifndef" => {
                let current = self.test(key, text);
                self.stack.push(Chain {
                    start: span.end,
                    taken: vec![],
                    current: Some(current),
                });
            }
            "elif" | "else" => {
                let Some(last) = self.stack.pop() else { return };
                let mut taken = last.taken.clone();
                if let Some(test) = &last.current {
                    taken.push(test.clone());
                }
                self.masked.push(last.finish(span.start));
                let current = (key == "elif").then(|| self.test(key, text));
                self.stack.push(Chain {
                    start: span.end,
                    taken,
                    current,
                });
            }
            "endif" => {
                let Some(last) = self.stack.pop() else { return };
                self.masked.push(last.finish(span.start));
            }
            "define" | "undef" => {
                let mut parts = text.split_whitespace();
                if let Some(name) = parts.next() {
                    let value = match (key, parts.next()) {
                        ("undef", _) | (_, Some("0")) => Some(false),
                        (_, None | Some("1")) => Some(true),
                        _ => None,
                    };
                    let value = self.stack.is_empty().then_some(value).flatten();
                    self.definitions.insert(name.to_string(), value);
                    let defined = self.stack.is_empty().then_some(key == "define");
                    self.definitions.insert(format!("defined:{name}"), defined);
                }
                return;
            }
            _ => return,
        }
        self.masked.push(BuildRegion {
            range: span,
            condition: Condition::always(false),
        });
    }

    fn test(&self, key: &str, text: &str) -> Condition {
        let symbol = |name: &str| {
            let clean = name.strip_prefix("defined:").unwrap_or(name);
            let lookup = if matches!(key, "ifdef" | "ifndef") {
                format!("defined:{name}")
            } else {
                name.to_string()
            };
            if let Some(value) = self.definitions.get(&lookup) {
                return value.map(Condition::always);
            }
            match clean {
                "true" | "1" => Some(Condition::always(true)),
                "false" | "0" => Some(Condition::always(false)),
                _ if clean.starts_with(|c: char| c.is_ascii_digit()) => None,
                _ => Some(Condition::Flag(format!("symbol:{clean}"))),
            }
        };
        let condition = expression(text, &symbol);
        if key == "ifndef" {
            condition.inverted()
        } else {
            condition
        }
    }
}

/// The grammar identifies comments and strings even in the arms a frontend skips.
pub fn directives(file: &SourceFile, grammar: Language) -> Vec<BuildRegion> {
    let source = &file.contents;
    if !source.contains('#') {
        return vec![];
    }
    let Ok(tree) = parse_source(grammar, source) else {
        return vec![];
    };
    let root = tree.root_node();
    let mut found = Directives::default();
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let Some(rest) = line.trim_start().strip_prefix('#') else {
            continue;
        };
        let hash = offset - rest.len() - 1;
        let token = root.descendant_for_byte_range(hash, hash + 1);
        if token.is_some_and(|token| {
            token.kind().contains("comment") || token.kind().contains("string")
        }) {
            continue;
        }
        let text = rest.split("//").next().unwrap_or("").trim();
        let end = text
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(text.len());
        let (key, test) = text.split_at(end);
        let test = test.trim();
        // The first inclusion of a guarded header starts with its guard unset.
        let guard = key == "ifndef"
            && found.masked.is_empty()
            && source[offset..]
                .trim_start()
                .strip_prefix("#define")
                .is_some_and(|tail| tail.split_whitespace().next() == Some(test));
        if guard {
            found.visit(start..offset, "if", "1");
        } else {
            found.visit(start..offset, key, test);
        }
    }
    found.masked
}

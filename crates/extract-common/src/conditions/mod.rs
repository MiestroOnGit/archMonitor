//! Build constraints in Go, C, C++, and C#.
mod directives;
pub use directives::directives;

use archmonitor_plugin_api::Condition;

/// Parse the shared !, && and || syntax. Leave unsupported operators unknown.
pub fn expression(text: &str, atom: &impl Fn(&str) -> Option<Condition>) -> Condition {
    let mut input = Input { rest: text, atom };
    let value = (text.len() <= 4096).then(|| input.any(0)).flatten();
    value
        .filter(|_| input.rest.trim().is_empty())
        .unwrap_or_else(|| Condition::Unknown(text.to_string()))
}

struct Input<'a, F> {
    rest: &'a str,
    atom: F,
}

impl<'a, F: Fn(&str) -> Option<Condition>> Input<'a, F> {
    fn take(&mut self, what: &str) -> bool {
        if let Some(rest) = self.rest.trim_start().strip_prefix(what) {
            self.rest = rest;
            return true;
        }
        false
    }

    fn any(&mut self, depth: usize) -> Option<Condition> {
        let mut values = vec![self.all(depth)?];
        while self.take("||") {
            values.push(self.all(depth)?);
        }
        Some(Condition::Any(values))
    }

    fn all(&mut self, depth: usize) -> Option<Condition> {
        let mut values = vec![self.value(depth)?];
        while self.take("&&") {
            values.push(self.value(depth)?);
        }
        Some(Condition::All(values))
    }

    fn value(&mut self, depth: usize) -> Option<Condition> {
        if depth > 64 {
            return None;
        }
        if self.take("!") {
            return Some(self.value(depth + 1)?.inverted());
        }
        if self.take("(") {
            let value = self.any(depth + 1)?;
            return self.take(")").then_some(value);
        }
        let word = self.word()?;
        if word == "defined" {
            let grouped = self.take("(");
            let name = self.word()?;
            if grouped && !self.take(")") {
                return None;
            }
            return (self.atom)(&format!("defined:{name}"));
        }
        (self.atom)(word)
    }

    fn word(&mut self) -> Option<&'a str> {
        let text = self.rest.trim_start();
        let end = text
            .find(|c: char| !c.is_alphanumeric() && c != '_' && c != '.')
            .unwrap_or(text.len());
        self.rest = &text[end..];
        (end > 0).then_some(&text[..end])
    }
}

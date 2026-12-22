//! Trait implementations that macros write, read from their tokens.

use std::collections::BTreeSet;

/// The name in `zero!(…)`, and the arguments that may be a type or trait.
pub(crate) fn call_parts(text: &str) -> Option<(String, BTreeSet<String>)> {
    let (path, arguments) = text.split_once('!')?;
    let name = path.rsplit("::").next()?.trim().to_string();
    let words = arguments
        .split(|ch| !is_word(ch))
        .filter(|word| word.starts_with(char::is_uppercase))
        .map(str::to_string)
        .collect();
    Some((name, words))
}

/// The name in `macro_rules! zero { … }`, when it implements a trait that its
/// caller names: `impl $name for $t`.
pub(crate) fn takes_trait(definition: &str) -> Option<String> {
    let mut traits = raw_traits(definition);
    let is_parameter = |path: &String| path.starts_with('$') && !path.starts_with("$crate");
    traits.any(|path| is_parameter(&path)).then_some(())?;
    let (_, rest) = definition.split_once('!')?;
    let name = rest.trim_start().split(|ch| !is_word(ch)).next()?;
    Some(name.to_string())
}

/// Trait paths of the `impl Trait for` sequences in the tokens of a macro.
pub(crate) fn impls_in_tokens(text: &str) -> Vec<Vec<String>> {
    raw_traits(text)
        .map(|path| segments(&path))
        .filter(|path| !path.is_empty())
        .collect()
}

pub(crate) fn segments(path: &str) -> Vec<String> {
    let parts = path.split("::").map(str::trim);
    parts
        .filter(|part| !part.is_empty() && !part.starts_with('$'))
        .map(str::to_string)
        .collect()
}

fn raw_traits(text: &str) -> impl Iterator<Item = String> + '_ {
    let starts = text.match_indices("impl").filter(|(at, word)| {
        let before = text[..*at].chars().next_back();
        let after = text[at + word.len()..].chars().next();
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    });
    starts.filter_map(|(at, word)| trait_before_for(&text[at + word.len()..]))
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// `$crate::Zero` in `<T> $crate::Zero<T> for $t`. `impl Into<u8>` in a parameter
/// list has no `for`.
fn trait_before_for(rest: &str) -> Option<String> {
    let mut depth = 0_i32;
    let mut path = String::new();
    for (at, ch) in rest.char_indices() {
        match ch {
            '<' => depth += 1,
            '>' => depth -= 1,
            '{' | '}' | ';' | '(' | ')' | ',' if depth == 0 => return None,
            _ if depth > 0 => {}
            _ if ch.is_whitespace() && rest[at..].trim_start().starts_with("for ") => {
                return Some(path.trim().to_string());
            }
            _ => path.push(ch),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{call_parts, impls_in_tokens, takes_trait};

    #[test]
    fn impls_are_found_in_macro_tokens() {
        for (tokens, expected) in [
            ("$(impl Zero for $t { fn z() {} })*", vec!["Zero"]),
            (
                "unsafe impl<T: A<B>> $crate::Zero<T> for $t {}",
                vec!["Zero"],
            ),
            (
                "impl a::Port for A {} impl B\nfor C {}",
                vec!["a::Port", "B"],
            ),
            ("fn f(x: impl Zero) { for y in z {} }", vec![]),
            ("impl $name for $t {}", vec![]),
            ("impl $t { fn new() {} }", vec![]),
            ("simple_impl Zero for x; impl", vec![]),
        ] {
            let found: Vec<_> = impls_in_tokens(tokens)
                .iter()
                .map(|path| path.join("::"))
                .collect();
            assert_eq!(found, expected, "{tokens}");
        }
    }

    #[test]
    fn macros_that_take_a_trait_are_known() {
        let zero = "macro_rules! zero { ($n:ident, $t:ty) => { impl $n<$t> for $t {} } }";
        assert_eq!(takes_trait(zero).as_deref(), Some("zero"));
        let fixed = "macro_rules! zero { ($t:ty) => { impl $crate::Zero for $t {} } }";
        assert_eq!(takes_trait(fixed), None);
        let (name, words) = call_parts("shop::zero!(Zero for u8 Wrapping<T>);").unwrap();
        assert_eq!(name, "zero");
        assert_eq!(
            words.into_iter().collect::<Vec<_>>(),
            ["T", "Wrapping", "Zero"]
        );
    }
}

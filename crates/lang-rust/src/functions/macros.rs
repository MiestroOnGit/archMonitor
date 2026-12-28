//! Macros that take plain expressions, such as `println!`. The grammar only has tokens for
//! what is in a macro, so these become calls for it.

/// Macros of the standard library and of `anyhow` that may start with something else than
/// a text.
const PLAIN_MACROS: &[&str] = &[
    "assert",
    "assert_eq",
    "assert_ne",
    "dbg",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "ensure",
    "panic",
    "write",
    "writeln",
];

/// The source with `format ("{}", a)` for `format!("{}", a)`, and `[a, b]` for
/// `vec![a, b]`. Each byte keeps its place. `None` if there is no such macro.
pub(super) fn macros_as_calls(source: &str) -> Option<String> {
    let mut changed = source.as_bytes().to_vec();
    let mut is_changed = false;
    for (mark, _) in source.match_indices('!') {
        let rest = source[mark + 1..].trim_start();
        let before = &source[..mark];
        let is_word = |ch: char| ch.is_alphanumeric() || ch == '_';
        let name = &before[before.trim_end_matches(is_word).len()..];
        if name == "vec" && rest.starts_with('[') {
            changed[mark - name.len()..=mark].fill(b' ');
            is_changed = true;
        } else if let Some(content) = rest.strip_prefix('(') {
            // With a text first, the others are what stands in its gaps.
            let has_text = !name.is_empty() && content.trim_start().starts_with('"');
            if has_text || PLAIN_MACROS.contains(&name) {
                changed[mark] = b' ';
                is_changed = true;
            }
        }
    }
    // Only ASCII bytes changed.
    let changed = is_changed.then(|| String::from_utf8(changed).ok());
    changed.flatten()
}

#[cfg(test)]
mod tests {
    use super::macros_as_calls;

    #[test]
    fn a_macro_with_plain_arguments_becomes_a_call() {
        let change = |source: &str| macros_as_calls(source).unwrap();
        assert_eq!(
            change(r#"println!("{}", a.b())"#),
            r#"println ("{}", a.b())"#
        );
        assert_eq!(
            change("let é = assert_eq!(a, b);"),
            "let é = assert_eq (a, b);"
        );
        assert_eq!(change("vec![a, b].len()"), "    [a, b].len()");
    }

    #[test]
    fn other_macros_and_signs_stay() {
        let source = "if !(a) && b != (c) { matches!(a, b | c); select! { a = b => c } }";
        assert_eq!(macros_as_calls(source), None);
    }
}

//! Go syntax that is newer than the grammar, rewritten to older syntax of the same
//! length, so that lines and columns stay right.
//!
//! - `new(42)` takes a value since Go 1.26. The grammar expects a type.
//! - Methods may have type parameters since Go 1.27.

use archmonitor_plugin_api::SourceFile;

/// The files in a form that the grammar can read.
pub(crate) fn readable(files: &[SourceFile]) -> Vec<SourceFile> {
    let rewrite = |file: &SourceFile| SourceFile {
        contents: readable_text(&file.contents),
        ..file.clone()
    };
    files.iter().map(rewrite).collect()
}

/// The source in that form. Each byte keeps its place.
pub(crate) fn readable_text(source: &str) -> String {
    call_new_like_a_function(blank_method_type_parameters(source))
}

/// `func (r R) Map[T any](…)` becomes `func (r R) Map       (…)`.
fn blank_method_type_parameters(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        match method_type_parameters(line) {
            Some((start, end)) => {
                out.push_str(&line[..start]);
                out.extend(std::iter::repeat_n(' ', end - start));
                out.push_str(&line[end..]);
            }
            None => out.push_str(line),
        }
    }
    out
}

/// The range of `[T any]` in the first line of a method declaration.
fn method_type_parameters(line: &str) -> Option<(usize, usize)> {
    let receiver = line.strip_prefix("func (")?;
    let name = line.len() - receiver.len() - 1 + group_length(&line[5..])?;
    let start = name + line[name..].find(['[', '('])?;
    let end = start + group_length(&line[start..])?;
    let is_method = line[start..].starts_with('[') && line[end..].starts_with('(');
    is_method.then_some((start, end))
}

/// `new(42)` becomes `nev(42)`, a call like any other. `new(T)` stays.
fn call_new_like_a_function(mut source: String) -> String {
    let mut from = 0;
    while let Some(start) = source[from..].find("new(").map(|at| from + at) {
        from = start + "new(".len();
        let before = source[..start].chars().next_back();
        let is_call = before.is_none_or(|ch| !(ch.is_alphanumeric() || "_.".contains(ch)));
        let Some(length) = group_length(&source[from - 1..]).filter(|_| is_call) else {
            continue;
        };
        if !is_type(source[from..from + length - 2].trim()) {
            source.replace_range(start..start + 3, "nev");
        }
    }
    source
}

/// Whether the argument of `new` can be a type. A lone name may be either, and
/// reads the same way.
fn is_type(argument: &str) -> bool {
    let starts = [
        "*",
        "[",
        "map[",
        "chan ",
        "<-",
        "func(",
        "struct",
        "interface",
    ];
    let end = argument
        .find(|ch: char| !(ch.is_alphanumeric() || "_.".contains(ch)))
        .unwrap_or(argument.len());
    let (name, rest) = argument.split_at(end);
    let is_name = name.starts_with(|ch: char| ch.is_alphabetic() || ch == '_');
    let is_constant = matches!(name, "true" | "false" | "nil" | "iota");
    starts.iter().any(|start| argument.starts_with(start))
        || is_name
            && !is_constant
            && (rest.is_empty() || group_length(rest) == Some(rest.len()) && rest.starts_with('['))
}

/// Length of the bracketed group at the start of `source`.
fn group_length(source: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quote = None;
    let mut escaped = false;
    for (index, ch) in source.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match (quote, ch) {
            (Some(open), '\\') if open != '`' => escaped = true,
            (Some(open), _) if open == ch => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(ch),
            (None, '(' | '[' | '{') => depth += 1,
            (None, ')' | ']' | '}') => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return (index > 0).then_some(index + 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{blank_method_type_parameters, call_new_like_a_function};

    #[test]
    fn method_type_parameters_are_blanked() {
        for (source, expected) in [
            (
                "func (r R[T]) Map[K comparable, V []int](f int) {\n",
                "func (r R[T]) Map                       (f int) {\n",
            ),
            (
                "func (r R) Map(f [2]int) {\n",
                "func (r R) Map(f [2]int) {\n",
            ),
            ("func Map[T any](f T) {\n", "func Map[T any](f T) {\n"),
        ] {
            assert_eq!(blank_method_type_parameters(source), expected);
        }
    }

    #[test]
    fn new_with_a_value_becomes_a_call() {
        for value in [
            "42", "\"a)\"", "-1", "true", "f(x)", "a + b", "T{1}", "xs[0].y",
        ] {
            let source = format!("x := new({value})");
            let expected = format!("x := nev({value})");
            assert_eq!(call_new_like_a_function(source), expected);
        }
        for ty in [
            "T",
            "pkg.T",
            "[]int",
            "map[string]int",
            "*T",
            "List[int]",
            "struct{ a int }",
            "func(int) int",
        ] {
            let source = format!("x := new({ty}); renew(1); a.new(2)");
            assert_eq!(call_new_like_a_function(source.clone()), source);
        }
    }
}

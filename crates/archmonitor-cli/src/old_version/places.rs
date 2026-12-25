//! Paths in the settings of a build lead to the repository. In the copy they have to
//! lead to the copy.

use serde_json::Value;
use std::path::Path;

/// What can stand before a path in a setting, besides an option such as `-I`.
const DELIMITERS: &[char] = &['"', '\'', '=', ':', ';', ',', '('];

/// Options of a compiler that have a path right behind them. All with one letter do.
const OPTIONS: [&str; 5] = ["-isystem", "-iquote", "-idirafter", "-include", "-isysroot"];

/// The ways to write the path of the repository, each with that of the copy.
pub(super) struct Places(Vec<(String, String)>);

impl Places {
    pub(super) fn new<'a>(roots: impl Iterator<Item = &'a Path>, copy: &Path) -> Self {
        let pairs = roots.flat_map(|root| written_forms(root).into_iter().zip(written_forms(copy)));
        let mut pairs: Vec<_> = pairs.collect();
        // The root of a drive would take in the files of the system, too.
        pairs.retain(|(old, _)| old.trim_end_matches(':').len() > 1);
        pairs.sort_by_key(|(old, _)| std::cmp::Reverse(old.len()));
        pairs.dedup();
        Self(pairs)
    }

    /// Lead the paths in a JSON file to the copy.
    pub(super) fn rewrite_json(&self, text: &str) -> String {
        match serde_json::from_str::<Value>(text) {
            Ok(mut value) => {
                self.rewrite_value(&mut value, false);
                value.to_string()
            }
            // A tsconfig can have comments.
            Err(_) => self.rewrite(text, false),
        }
    }

    fn rewrite_value(&self, value: &mut Value, is_command: bool) {
        match value {
            Value::String(text) => *text = self.rewrite(text, is_command),
            Value::Array(items) => items
                .iter_mut()
                .for_each(|item| self.rewrite_value(item, false)),
            Value::Object(fields) => fields
                .iter_mut()
                .for_each(|(name, item)| self.rewrite_value(item, name == "command")),
            _ => {}
        }
    }

    /// Lead the paths in `text` to the copy. In a command line, a path with a space
    /// gets quotes.
    pub(super) fn rewrite(&self, text: &str, is_command: bool) -> String {
        let mut out = String::with_capacity(text.len());
        let mut word = 0;
        let mut quote = None;
        let mut at = 0;
        while let Some(ch) = text[at..].chars().next() {
            if let Some((old, new)) = self.place_at(&text[word..at], &text[at..]) {
                let needs_quotes = is_command && quote.is_none() && new.contains(' ');
                let mark = needs_quotes.then_some('"');
                out.extend(mark);
                out.push_str(new);
                out.extend(mark);
                at += old.len();
                continue;
            }
            match quote {
                Some(open) if open == ch => quote = None,
                None if matches!(ch, '"' | '\'') => quote = Some(ch),
                _ => {}
            }
            out.push(ch);
            at += ch.len_utf8();
            if ch.is_whitespace() || DELIMITERS.contains(&ch) {
                word = at;
            }
        }
        out
    }

    /// The place that `rest` starts with, if a path can start after `before`.
    fn place_at(&self, before: &str, rest: &str) -> Option<&(String, String)> {
        let is_letter = before.starts_with('-') && before.len() == 2;
        let can_start = before.is_empty() || is_letter || OPTIONS.contains(&before);
        let mut places = self.0.iter();
        places.find(|(old, _)| {
            // A drive letter does not stand in the middle of a path.
            (can_start || !old.starts_with('/'))
                && starts_with_path(rest, old)
                && is_end_of_name(&rest[old.len()..])
        })
    }
}

/// Windows does not tell `c:` from `C:`.
fn starts_with_path(text: &str, path: &str) -> bool {
    let drive = if path.as_bytes().get(1) == Some(&b':') {
        1
    } else {
        0
    };
    let starts = (text.get(..drive), text.get(drive..));
    let (Some(text_drive), Some(text)) = starts else {
        return false;
    };
    text_drive.eq_ignore_ascii_case(&path[..drive]) && text.starts_with(&path[drive..])
}

fn is_end_of_name(rest: &str) -> bool {
    let next = rest.chars().next();
    next.is_none_or(|ch| ch.is_whitespace() || "/\\".contains(ch) || DELIMITERS.contains(&ch))
}

/// A path as it is, with the backslashes of Windows, and as JSON has those.
fn written_forms(path: &Path) -> [String; 3] {
    let path = path.to_string_lossy();
    let path = path.trim_end_matches(['/', '\\']);
    [
        path.replace('\\', "/"),
        path.to_string(),
        path.replace('\\', "\\\\"),
    ]
}

#[cfg(test)]
mod tests {
    use super::Places;
    use std::path::Path;

    fn places(old: &str, new: &str) -> Places {
        Places::new([Path::new(old)].into_iter(), Path::new(new))
    }

    #[test]
    fn only_whole_paths_of_the_repository_change() {
        let places = places("/app", "/tmp/x");
        for (text, expected) in [
            ("/app", "/tmp/x"),
            ("-I/app -c /app/a.c", "-I/tmp/x -c /tmp/x/a.c"),
            ("-I/app/src/app/b", "-I/tmp/x/src/app/b"),
            ("-isystem/app/b", "-isystem/tmp/x/b"),
            ("--sysroot=/app/s", "--sysroot=/tmp/x/s"),
            ("-Isrc/app/b", "-Isrc/app/b"),
            ("-I../x/app", "-I../x/app"),
            ("src/app/b", "src/app/b"),
            ("/apple", "/apple"),
        ] {
            assert_eq!(places.rewrite(text, false), expected);
        }
    }

    #[test]
    fn a_repository_at_the_root_of_a_drive_changes_nothing() {
        for root in ["/", "C:/"] {
            assert_eq!(places(root, "/tmp/x").rewrite("/a C:/b", false), "/a C:/b");
        }
    }

    #[test]
    fn a_drive_letter_has_no_case() {
        let places = places("C:/app", "D:/x");
        assert_eq!(places.rewrite("/Ic:/app/a", false), "/ID:/x/a");
    }

    #[test]
    fn a_command_gets_quotes_where_it_has_none() {
        let places = places("/app", "/my tmp");
        let text = "cc -I/app/src \"-I/app/b\"";
        let expected = "cc -I\"/my tmp\"/src \"-I/my tmp/b\"";
        assert_eq!(places.rewrite(text, true), expected);
    }

    #[test]
    fn escaped_letters_in_json_are_read() {
        let places = places("/jos\u{e9}", "/tmp/x");
        let text = r#"[{"file": "/jos\u00e9/a.c"}]"#;
        assert_eq!(places.rewrite_json(text), r#"[{"file":"/tmp/x/a.c"}]"#);
    }
}

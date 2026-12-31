//! JSONC comment and trailing-comma stripping for tsconfig/jsconfig files.

use std::fs;
use std::path::Path;

/// Read project settings with the same JSON dialect during indexing and extraction.
pub fn read_jsonc(config_path: &Path) -> Option<serde_json::Value> {
    let raw = fs::read_to_string(config_path).ok()?;
    // Some editors on Windows start the file with a byte order mark.
    let text = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    serde_json::from_str(&strip_jsonc(text)).ok()
}

fn strip_jsonc(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let stripped = strip_jsonc_comments(&chars);
    strip_trailing_commas(&stripped)
}

fn strip_jsonc_comments(chars: &[char]) -> String {
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escape = false;
    while i < chars.len() {
        i = step_jsonc_comment(chars, i, &mut out, &mut in_string, &mut escape);
    }
    out
}

fn step_jsonc_comment(
    chars: &[char],
    i: usize,
    out: &mut String,
    in_string: &mut bool,
    escape: &mut bool,
) -> usize {
    let ch = chars[i];
    if *in_string {
        return push_string_char(ch, i, out, escape, in_string);
    }
    if ch == '"' {
        *in_string = true;
        out.push(ch);
        return i + 1;
    }
    if let Some(next) = skip_comment(chars, i) {
        return next;
    }
    out.push(ch);
    i + 1
}

fn skip_comment(chars: &[char], i: usize) -> Option<usize> {
    if chars[i] != '/' || i + 1 >= chars.len() {
        return None;
    }
    match chars[i + 1] {
        '/' => Some(skip_line_comment(chars, i + 2)),
        '*' => Some(skip_block_comment(chars, i + 2)),
        _ => None,
    }
}

fn skip_line_comment(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i] != '\n' {
        i += 1;
    }
    i
}

fn skip_block_comment(chars: &[char], mut i: usize) -> usize {
    while i + 1 < chars.len() && !is_block_comment_end(chars, i) {
        i += 1;
    }
    (i + 2).min(chars.len())
}

fn is_block_comment_end(chars: &[char], i: usize) -> bool {
    chars[i] == '*' && chars[i + 1] == '/'
}

fn strip_trailing_commas(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escape = false;
    while i < chars.len() {
        i = step_trailing_comma(&chars, i, &mut out, &mut in_string, &mut escape);
    }
    out
}

fn step_trailing_comma(
    chars: &[char],
    i: usize,
    out: &mut String,
    in_string: &mut bool,
    escape: &mut bool,
) -> usize {
    let ch = chars[i];
    if *in_string {
        return push_string_char(ch, i, out, escape, in_string);
    }
    if ch == '"' {
        *in_string = true;
        out.push(ch);
        return i + 1;
    }
    if ch == ',' && comma_is_trailing(chars, i) {
        return i + 1;
    }
    out.push(ch);
    i + 1
}

fn comma_is_trailing(chars: &[char], i: usize) -> bool {
    let mut j = i + 1;
    while j < chars.len() && chars[j].is_whitespace() {
        j += 1;
    }
    j < chars.len() && (chars[j] == '}' || chars[j] == ']')
}

fn push_string_char(
    ch: char,
    i: usize,
    out: &mut String,
    escape: &mut bool,
    in_string: &mut bool,
) -> usize {
    out.push(ch);
    update_string_state(ch, escape, in_string);
    i + 1
}

fn update_string_state(ch: char, escape: &mut bool, in_string: &mut bool) {
    if *escape {
        *escape = false;
        return;
    }
    if ch == '\\' {
        *escape = true;
        return;
    }
    if ch == '"' {
        *in_string = false;
    }
}

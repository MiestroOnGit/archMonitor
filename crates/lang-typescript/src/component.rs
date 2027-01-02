//! Vue and Svelte components, reduced to the code in their `<script>` blocks.
pub(crate) mod template;

use archmonitor_plugin_api::{SourceComment, SourceFile};
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Vue,
    Svelte,
}

/// Pairs of script ranges and the byte where each begins in the component.
#[derive(Default)]
pub(crate) struct ScriptMap(Vec<(Range<usize>, usize)>);

impl ScriptMap {
    pub(crate) fn original(&self, bytes: Range<usize>) -> Option<Range<usize>> {
        let (range, start) = self
            .0
            .iter()
            .find(|(range, _)| range.start <= bytes.start && bytes.end <= range.end)?;
        let offset = start + (bytes.start - range.start);
        Some(offset..offset + bytes.len())
    }
}

/// Files with everything outside `<script>` blanked. Lines keep their numbers.
pub(crate) fn script_only(files: &[SourceFile]) -> (Vec<SourceFile>, HashMap<PathBuf, ScriptMap>) {
    let mut maps = HashMap::new();
    let compiled = files
        .iter()
        .map(|file| {
            let Some((contents, map)) = script(file) else {
                return file.clone();
            };
            maps.insert(file.relative_path.clone(), map);
            SourceFile {
                contents,
                ..file.clone()
            }
        })
        .collect();
    (compiled, maps)
}

/// The script code of a component. `None` for a plain module.
pub(crate) fn script_source(file: &SourceFile) -> Option<String> {
    script(file).map(|(text, _)| text)
}

fn script(file: &SourceFile) -> Option<(String, ScriptMap)> {
    let kind = component_kind(file)?;
    let mut map = ScriptMap::default();
    let mut out = String::with_capacity(file.contents.len());
    let mut done = 0;
    for script in scripts(&file.contents, kind) {
        push_blank(&mut out, &file.contents[done..script.start]);
        if let Some(module) = script.src.filter(|_| kind == Kind::Vue) {
            // The file that `src` names stands in for the block.
            out.push_str("import ");
            let start = out.len();
            out.push_str(&format!("{module:?}"));
            // Only the original quoted literal has an indexed counterpart.
            if out.len() == start + module.len() + 2 {
                let original = module.as_ptr() as usize - file.contents.as_ptr() as usize - 1;
                map.0.push((start..out.len(), original));
            }
            out.push(';');
        }
        let start = out.len();
        out.push_str(&file.contents[script.start..script.end]);
        map.0.push((start..out.len(), script.start));
        done = script.end;
    }
    push_blank(&mut out, &file.contents[done..]);
    Some((out, map))
}

/// The script code of a component, with each byte in its place. `None` for a plain module.
pub(crate) fn script_in_place(file: &SourceFile) -> Option<String> {
    let kind = component_kind(file)?;
    let mut out = String::with_capacity(file.contents.len());
    let mut done = 0;
    let blank = |markup: &str| {
        let bytes = markup.bytes();
        let blank = bytes.map(|byte| if byte == b'\n' { '\n' } else { ' ' });
        blank.collect::<String>()
    };
    for script in scripts(&file.contents, kind) {
        out.push_str(&blank(&file.contents[done..script.start]));
        out.push_str(&file.contents[script.start..script.end]);
        done = script.end;
    }
    out.push_str(&blank(&file.contents[done..]));
    Some(out)
}

/// The `<!-- -->` comments of a component.
pub(crate) fn markup_comments(file: &SourceFile) -> Vec<SourceComment> {
    let Some(kind) = component_kind(file) else {
        return Vec::new();
    };
    let source = &file.contents;
    let scripts = scripts(source, kind);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = source[from..].find("<!--").map(|at| from + at) {
        let Some(length) = source[start..].find("-->") else {
            break;
        };
        from = start + length + "-->".len();
        let line_start = source[..start].rfind('\n').map_or(0, |at| at + 1);
        let after = source[from..].lines().next().unwrap_or_default();
        let in_script = scripts
            .iter()
            .any(|script| (script.start..script.end).contains(&start));
        if !in_script {
            found.push(SourceComment {
                text: source[start..from].to_string(),
                line: source[..start].matches('\n').count() as u32 + 1,
                beside_code: !(source[line_start..start].trim().is_empty()
                    && after.trim().is_empty()),
            });
        }
    }
    found
}

fn component_kind(file: &SourceFile) -> Option<Kind> {
    let extension = file.relative_path.extension()?.to_str()?;
    match extension.to_ascii_lowercase().as_str() {
        "vue" => Some(Kind::Vue),
        "svelte" => Some(Kind::Svelte),
        _ => None,
    }
}

/// A script block. `start..end` is its code.
struct Script<'a> {
    start: usize,
    end: usize,
    src: Option<&'a str>,
}

fn scripts(source: &str, kind: Kind) -> Vec<Script<'_>> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < source.len() {
        let rest = &source[at..];
        if let Some(length) = skipped_length(rest, kind) {
            at += length;
            continue;
        }
        let Some(tag) = Tag::open(rest) else {
            at += rest.chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let start = at + tag.length;
        let end = start + content_length(&source[start..], &tag, kind);
        if tag.name == "script" && tag.holds_code() {
            let src = tag.attribute("src");
            found.push(Script { start, end, src });
        }
        at = end;
    }
    found
}

/// Length of a comment or a Svelte expression, neither of which holds blocks.
/// Without an end, it is text that only looks like one.
fn skipped_length(source: &str, kind: Kind) -> Option<usize> {
    if source.starts_with("<!--") {
        Some(source.find("-->").unwrap_or(1))
    } else if kind == Kind::Svelte && source.starts_with('{') {
        Some(expression_length(source).unwrap_or(1))
    } else {
        None
    }
}

/// Length of what to skip after an opening tag to get past its block.
fn content_length(source: &str, tag: &Tag<'_>, kind: Kind) -> usize {
    match tag.name {
        _ if tag.self_closing => 0,
        "script" | "style" => raw_length(source, tag.name),
        // Vue reads only its top-level blocks, so skip the others whole.
        _ if kind == Kind::Vue => block_length(source, tag.name),
        _ => 0,
    }
}

struct Tag<'a> {
    name: &'a str,
    text: &'a str,
    length: usize,
    self_closing: bool,
}

impl<'a> Tag<'a> {
    fn open(source: &'a str) -> Option<Self> {
        let name = source.strip_prefix('<')?;
        let is_name = |ch: char| ch.is_ascii_alphanumeric() || "-_:.".contains(ch);
        let name = &name[..name.find(|ch| !is_name(ch)).unwrap_or(name.len())];
        name.starts_with(|ch: char| ch.is_ascii_alphabetic())
            .then_some(())?;
        let length = tag_end(source)?;
        let text = &source[..length];
        Some(Self {
            name,
            text,
            length,
            self_closing: text.ends_with("/>"),
        })
    }

    /// False for data such as `type="application/ld+json"`.
    fn holds_code(&self) -> bool {
        self.attribute("type").is_none_or(|kind| {
            let kind = kind.to_ascii_lowercase();
            kind == "module" || kind.contains("javascript") || kind.contains("typescript")
        })
    }

    fn attribute(&self, name: &str) -> Option<&'a str> {
        let starts = self.text.match_indices(name);
        starts
            .filter(|(at, _)| self.text[..*at].ends_with(char::is_whitespace))
            .find_map(|(at, _)| {
                let value = self.text[at + name.len()..].trim_start();
                let value = value.strip_prefix('=')?.trim_start();
                let quote = value.chars().next().filter(|ch| "\"'".contains(*ch))?;
                value[1..].split(quote).next()
            })
    }
}

/// Length of an opening tag. A `>` inside a quoted attribute, such as
/// `generic="T extends List<Item>"`, or inside `{a > b}` does not end it.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    let mut braces = 0;
    for (index, ch) in tag.char_indices() {
        match (quote, ch) {
            (Some(open), _) if open == ch => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(ch),
            (None, '{') => braces += 1,
            (None, '}') => braces -= 1,
            (None, '>') if braces <= 0 => return Some(index + 1),
            _ => {}
        }
    }
    None
}

/// Length of raw text up to its closing tag.
fn raw_length(source: &str, name: &str) -> usize {
    let close = format!("</{name}");
    source.find(&close).unwrap_or(source.len())
}

/// Length of a block up to its own closing tag, past nested tags of its name.
fn block_length(source: &str, name: &str) -> usize {
    let close = format!("</{name}");
    let mut depth = 1;
    let mut at = 0;
    while let Some(next) = source[at..].find('<').map(|next| at + next) {
        let rest = &source[next..];
        let tag = Tag::open(rest);
        if rest.starts_with(&close) {
            depth -= 1;
        } else if tag.is_some_and(|tag| tag.name == name && !tag.self_closing) {
            depth += 1;
        }
        if depth == 0 {
            return next;
        }
        at = next + 1;
    }
    source.len()
}

/// Length of a Svelte `{…}` expression. Strings in it may hold tags.
fn expression_length(source: &str) -> Option<usize> {
    let mut quote = None;
    let mut depth = 0;
    let mut escaped = false;
    for (index, ch) in source.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match (quote, ch) {
            (Some(_), '\\') => escaped = true,
            (Some(open), _) if open == ch => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'' | '`') => quote = Some(ch),
            (None, '{') => depth += 1,
            (None, '}') => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return Some(index + 1);
        }
    }
    None
}

fn push_blank(out: &mut String, markup: &str) {
    out.extend(markup.chars().filter(|ch| *ch == '\n'));
}

#[cfg(test)]
mod tests {
    use super::{markup_comments, script_source};
    use archmonitor_plugin_api::{LanguageId, SourceFile};

    fn file(name: &str, contents: &str) -> SourceFile {
        SourceFile {
            path: name.into(),
            relative_path: name.into(),
            language: LanguageId::typescript(),
            contents: contents.into(),
        }
    }

    fn vue(source: &str) -> String {
        script_source(&file("A.vue", source)).unwrap()
    }

    fn svelte(source: &str) -> String {
        script_source(&file("A.svelte", source)).unwrap()
    }

    #[test]
    fn scripts_keep_their_line_numbers() {
        let source = "<template>\n  <p>{{ a < b }}</p>\n</template>\n<script setup lang=\"ts\" generic=\"T extends L<I>\">\nimport x from './x';\n</script>\n<style>\n</style>\n";
        assert_eq!(vue(source), "\n\n\n\nimport x from './x';\n\n\n\n");
    }

    #[test]
    fn every_script_block_counts_and_comments_do_not() {
        let source = "<!-- <script>no</script> -->\n<script context=\"module\">one</script>\n<scripted>no</scripted>\n<script>two</script>";
        assert_eq!(vue(source), "\none\n\ntwo");
        assert_eq!(svelte(source), "\none\n\ntwo");
    }

    #[test]
    fn vue_reads_only_top_level_scripts() {
        let source = "<template>\n<template #a>\"<!--\"</template>\n<p>it's</p>\n</template>\n<docs>\n<script>no</script>\n</docs>\n<script>yes</script>";
        assert_eq!(vue(source), "\n\n\n\n\n\n\nyes");
    }

    #[test]
    fn vue_scripts_may_name_a_file() {
        let source =
            "<template/>\n<script lang=\"ts\" src=\"../db.ts\"></script>\n<script src='./b' />";
        assert_eq!(vue(source), "\nimport \"../db.ts\";\nimport \"./b\";");
    }

    #[test]
    fn svelte_expressions_and_data_are_not_scripts() {
        let source = "<svelte:head>\n{@html `<script type=\"application/ld+json\">${JSON.stringify(ld)}<\\/script>`}\n<script type=\"application/ld+json\">{\"a\": 1}</script>\n</svelte:head>\n<p class={a > b ? '<script>' : ''}>don't</p>\n<script lang=\"ts\">yes</script>";
        assert_eq!(svelte(source), "\n\n\n\n\nyes");
    }

    #[test]
    fn comments_in_markup_are_found() {
        let source =
            "<!-- one -->\n<script>\nconst a = '<!-- no -->';\n</script>\n<p/> <!-- two\n -->\n";
        let found = markup_comments(&file("A.vue", source));
        let found: Vec<_> = found.iter().map(|it| (it.line, it.beside_code)).collect();
        assert_eq!(found, [(1, false), (5, true)]);
    }
}

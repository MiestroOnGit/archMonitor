//! Vue and Svelte components, reduced to the code in their `<script>` blocks.

use archmonitor_plugin_api::SourceFile;

/// Files with everything outside `<script>` blanked. Lines keep their numbers.
pub(crate) fn script_only(files: &[SourceFile]) -> Vec<SourceFile> {
    files
        .iter()
        .map(|file| SourceFile {
            contents: script_source(file).unwrap_or_else(|| file.contents.clone()),
            ..file.clone()
        })
        .collect()
}

/// The script code of a component. `None` for a plain module.
pub(crate) fn script_source(file: &SourceFile) -> Option<String> {
    let extension = file.relative_path.extension()?.to_str()?;
    let is_component = ["vue", "svelte"]
        .iter()
        .any(|name| extension.eq_ignore_ascii_case(name));
    is_component.then(|| keep_scripts(&file.contents))
}

fn keep_scripts(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some((markup, script, after)) = next_script(rest) {
        push_blank(&mut out, markup);
        out.push_str(script);
        rest = after;
    }
    push_blank(&mut out, rest);
    out
}

/// Split at the next script block: the markup before it, its code, and the rest
/// from the closing tag on.
fn next_script(source: &str) -> Option<(&str, &str, &str)> {
    let mut from = 0;
    loop {
        let start = from + source[from..].find('<')?;
        let tag = &source[start..];
        if tag.starts_with("<!--") {
            from = start + tag.find("-->")?;
        } else if is_script_tag(tag) {
            let open_end = start + tag_end(tag)?;
            if source[..open_end].ends_with("/>") {
                from = open_end;
                continue;
            }
            let close = source[open_end..].find("</script")? + open_end;
            return Some((
                &source[..open_end],
                &source[open_end..close],
                &source[close..],
            ));
        } else {
            from = start + 1;
        }
    }
}

fn is_script_tag(tag: &str) -> bool {
    tag.strip_prefix("<script").is_some_and(|rest| {
        rest.starts_with(|ch: char| ch == '>' || ch == '/' || ch.is_whitespace())
    })
}

/// Length of the opening tag. A `>` inside a quoted attribute, such as
/// `generic="T extends List<Item>"`, does not end it.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote = None;
    for (index, ch) in tag.char_indices() {
        match (quote, ch) {
            (Some(open), _) if open == ch => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(ch),
            (None, '>') => return Some(index + 1),
            _ => {}
        }
    }
    None
}

fn push_blank(out: &mut String, markup: &str) {
    out.extend(markup.chars().filter(|ch| *ch == '\n'));
}

#[cfg(test)]
mod tests {
    use super::keep_scripts;

    #[test]
    fn scripts_keep_their_line_numbers() {
        let source = "<template>\n  <p>{{ a < b }}</p>\n</template>\n<script setup lang=\"ts\" generic=\"T extends L<I>\">\nimport x from './x';\n</script>\n<style>\n</style>\n";
        assert_eq!(keep_scripts(source), "\n\n\n\nimport x from './x';\n\n\n\n");
    }

    #[test]
    fn every_script_block_counts_and_comments_do_not() {
        let source = "<!-- <script>no</script> -->\n<script src=\"./a.ts\" />\n<script context=\"module\">one</script>\n<scripted>no</scripted>\n<script>two</script>";
        assert_eq!(keep_scripts(source), "\n\none\n\ntwo");
    }
}

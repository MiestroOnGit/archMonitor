//! Type references whose literals are inside comment nodes.

use super::PendingImport;
use archmonitor_plugin_api::{PackageId, Site};
use std::ops::Range;
use std::path::Path;
use tree_sitter::Node;

pub fn comment_imports(
    comment: Node<'_>,
    source: &str,
    file: &Path,
    package: &PackageId,
    site: impl Fn(Range<usize>) -> Option<Site>,
    imports: &mut Vec<PendingImport>,
) {
    let text = crate::node_text(comment, source);
    let mut add = |quoted: &str, line: usize, relative: bool| {
        let start = quoted.as_ptr() as usize - source.as_ptr() as usize;
        let mut specifier = super::unquote(quoted);
        if relative && !super::is_relative_specifier(&specifier) && !specifier.starts_with('/') {
            specifier.insert_str(0, "./");
        }
        imports.push(PendingImport {
            from_file: file.to_owned(),
            site: site(start..start + quoted.len()),
            from_package: package.clone(),
            line: (comment.start_position().row + line + 1) as u32,
            specifier,
            type_only: true,
            require: false,
        });
    };
    if let Some(jsdoc) = text.strip_prefix("/**") {
        for (line, text) in jsdoc.lines().enumerate() {
            let tag = text.trim_start().trim_start_matches('*').trim_start();
            for quoted in jsdoc_imports(tag) {
                add(quoted, line, false);
            }
        }
    } else if let Some(path) = reference_path(comment, text) {
        add(path, 0, true);
    }
}

fn quoted(text: &str) -> Option<&str> {
    let text = text.trim_start();
    let delimiter = text.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let end = text[1..].find(delimiter)?;
    (end > 0).then_some(&text[..end + 2])
}

fn jsdoc_imports(tag: &str) -> Vec<&str> {
    if let Some(binding) = tag.strip_prefix("@import ") {
        return binding
            .rsplit_once(" from ")
            .and_then(|(_, path)| quoted(path))
            .into_iter()
            .collect();
    }
    // A code example such as `import("m")` in prose is not a type query.
    let Some((prefix, ty)) = tag.split_once('{') else {
        return Vec::new();
    };
    if !prefix.starts_with('@') || prefix.trim_end().contains(char::is_whitespace) {
        return Vec::new();
    }
    let Some((ty, _)) = ty.rsplit_once('}') else {
        return Vec::new();
    };
    ty.match_indices("import(")
        .filter(|(pos, _)| !ty[..*pos].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
        .filter_map(|(pos, call)| {
            let start = ty[pos + call.len()..].trim_start();
            let literal = quoted(start)?;
            start[literal.len()..]
                .trim_start()
                .starts_with(')')
                .then_some(literal)
        })
        .collect()
}

fn reference_path<'a>(comment: Node<'_>, text: &'a str) -> Option<&'a str> {
    let tag = text
        .strip_prefix("///")?
        .trim_start()
        .strip_prefix("<reference")?;
    if !tag.starts_with(char::is_whitespace) || comment.parent()?.kind() != "program" {
        return None;
    }
    let mut prev = comment.prev_named_sibling();
    while let Some(node) = prev {
        if !matches!(node.kind(), "comment" | "hash_bang_line") {
            return None;
        }
        prev = node.prev_named_sibling();
    }
    let path = tag
        .trim_start()
        .strip_prefix("path")?
        .trim_start()
        .strip_prefix('=')?;
    let literal = quoted(path)?;
    tag.trim_end().ends_with("/>").then_some(literal)
}

//! The package that each directory holds. Files of another package may lie beside
//! it: external tests, and programs that the build leaves out.

use archmonitor_plugin_api::SourceFile;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// The package clause of each directory.
pub(crate) fn directory_clauses(files: &[SourceFile]) -> HashMap<PathBuf, String> {
    let mut counts: HashMap<PathBuf, BTreeMap<&str, usize>> = HashMap::new();
    for file in files {
        let Some(clause) = package_clause(&file.contents) else {
            continue;
        };
        // A file that is left out of the build only counts when there is no other.
        let weight = if is_left_out(&file.contents) { 1 } else { 1000 };
        let dir = file.relative_path.parent().unwrap_or(Path::new(""));
        let clauses = counts.entry(dir.to_path_buf()).or_default();
        *clauses.entry(clause).or_default() += weight;
    }
    counts
        .into_iter()
        .filter_map(|(dir, clauses)| {
            let rank = |(clause, count): &(&str, usize)| {
                let is_external_test = clause.ends_with("_test");
                (!is_external_test, *count, *clause != "main")
            };
            let (clause, _) = clauses.into_iter().max_by_key(rank)?;
            Some((dir, clause.to_string()))
        })
        .collect()
}

/// The name after `package`, which only comments may precede.
fn package_clause(source: &str) -> Option<&str> {
    let mut rest = source.trim_start_matches('\u{feff}').trim_start();
    loop {
        rest = if rest.starts_with("//") {
            rest.split_once('\n')?.1
        } else if rest.starts_with("/*") {
            rest.split_once("*/")?.1
        } else {
            break;
        };
        rest = rest.trim_start();
    }
    let name = rest.strip_prefix("package")?.trim_start();
    let end = name.find(|ch: char| !(ch.is_alphanumeric() || ch == '_'));
    Some(&name[..end.unwrap_or(name.len())])
}

/// `//go:build ignore` marks programs that are run by hand, such as generators.
fn is_left_out(source: &str) -> bool {
    let lines = source.lines().map(str::trim);
    lines
        .take_while(|line| line.is_empty() || line.starts_with("//"))
        .any(|line| matches!(line, "//go:build ignore" | "// +build ignore"))
}

#[cfg(test)]
mod tests {
    use super::{is_left_out, package_clause};

    #[test]
    fn clauses_are_found_behind_comments() {
        for source in [
            "package store\n",
            "// package main\n/* package\n x */ package store // y\n",
            "\u{feff}//go:build linux\n\npackage store;",
        ] {
            assert_eq!(package_clause(source), Some("store"), "{source}");
        }
        assert_eq!(package_clause("// nothing"), None);
        assert!(is_left_out(
            "// Copyright\n\n//go:build ignore\n\npackage main\n"
        ));
        assert!(!is_left_out("//go:build linux\n\npackage main\n"));
    }
}

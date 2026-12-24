mod copies;

use super::support::{finding, language_path_rule};
use super::test_paths::is_test_file_of;
use super::Rule;
use crate::graph::{ArchGraph, FileTokens, Token};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use archmonitor_plugin_api::{slash_path, LanguageId, TokenKind};
use copies::{find_copies, Copies, Place};
use std::collections::BTreeMap;

pub struct NoDuplicateCode;

/// Only files that are read the same way can be compared.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Group<'a> {
    language: &'a LanguageId,
    min_tokens: u64,
    ignore_names: bool,
}

struct ComparedFile<'a> {
    file: &'a FileTokens,
    tokens: Vec<Token>,
    rule: ResolvedRule,
}

impl Rule for NoDuplicateCode {
    fn id(&self) -> &'static str {
        "no_duplicate_code"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let mut groups: BTreeMap<Group<'_>, Vec<ComparedFile<'_>>> = BTreeMap::new();
        for file in &graph.tokens {
            let rule = language_path_rule(policies, &file.language, &file.path, self.id());
            let Some(rule) = rule else {
                continue;
            };
            let skip_tests = rule.params.skip_tests;
            if skip_tests && is_test_file_of(policies, &file.language, &file.path) {
                continue;
            }
            let group = Group {
                language: &file.language,
                min_tokens: rule.params.min_tokens,
                ignore_names: rule.params.ignore_names,
            };
            let tokens = file.tokens.iter().copied();
            groups.entry(group).or_default().push(ComparedFile {
                file,
                tokens: tokens
                    .filter(|token| !(skip_tests && token.in_test))
                    .collect(),
                rule,
            });
        }
        let mut findings = Vec::new();
        for (group, files) in &groups {
            let sequence = |file: &ComparedFile| {
                let tokens = file.tokens.iter();
                tokens
                    .map(|token| compared(token, group.ignore_names))
                    .collect()
            };
            let sequences: Vec<Vec<u64>> = files.iter().map(sequence).collect();
            let min = usize::try_from(group.min_tokens).unwrap_or(usize::MAX);
            let copies = find_copies(&sequences, min);
            findings.extend(
                copies
                    .iter()
                    .map(|copies| describe(self.id(), files, copies)),
            );
        }
        findings
    }
}

fn compared(token: &Token, ignore_names: bool) -> u64 {
    match token.kind {
        TokenKind::Name if ignore_names => 0,
        TokenKind::Literal if ignore_names => 1,
        _ => token.text,
    }
}

fn describe(rule_id: &str, files: &[ComparedFile<'_>], copies: &Copies) -> Finding {
    let lines = |(place, end): &(Place, usize)| {
        let tokens = &files[place.sequence].tokens;
        (tokens[place.start].line, tokens[end - 1].line)
    };
    let first = &copies.places[0];
    let file = &files[first.0.sequence];
    let (start, end) = lines(first);
    let mut others: Vec<String> = Vec::new();
    for (place, _) in &copies.places[1..] {
        let name = if place.sequence == first.0.sequence {
            "the same file".to_string()
        } else {
            slash_path(&files[place.sequence].file.path)
        };
        if !others.contains(&name) {
            others.push(name);
        }
    }
    let message = format!(
        "{} line(s) with {} tokens are also in {}",
        end - start + 1,
        copies.shared,
        others.join(", ")
    );
    let path = Some(file.file.path.clone());
    let severity = file.rule.severity;
    let mut finding = finding(rule_id, severity, message, path, Some(start), None, None)
        .measured(copies.shared as u64, file.rule.params.min_tokens);
    let related = copies.places[1..].iter().map(|copy| {
        let (start, end) = lines(copy);
        RelatedLocation {
            file: files[copy.0.sequence].file.path.clone(),
            line: Some(start),
            message: format!("to line {end}"),
        }
    });
    finding.related = related.collect();
    finding
}

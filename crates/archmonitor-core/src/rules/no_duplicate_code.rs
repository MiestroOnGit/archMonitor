mod copies;

use super::support::{finding, language_path_rule};
use super::test_paths::is_test_file_at;
use super::Rule;
use crate::config::Severity;
use crate::graph::{ArchGraph, FileTokens, Token};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use archmonitor_plugin_api::{slash_path, LanguageId, TokenKind};
use copies::{Copies, Pass, Place, Search};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub struct NoDuplicateCode;

/// A block with fewer different tokens than one in this many is a table.
const REPETITION: usize = 10;

/// Without names and values, a block with fewer different tokens than this is a table.
/// Even a list of calls such as `a.b(1, 2);` has seven.
const MIN_SHAPES: usize = 6;

/// What stands for each name when names are ignored, and for each literal.
const ANY_NAME: u64 = 0;
const ANY_LITERAL: u64 = 1;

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
        // Only files of one language can be compared.
        let mut languages: BTreeMap<&LanguageId, Vec<ComparedFile<'_>>> = BTreeMap::new();
        for file in &graph.tokens {
            let rule = language_path_rule(policies, &file.language, &file.path, self.id());
            let Some(rule) = rule else {
                continue;
            };
            let skip_tests = rule.params.skip_tests;
            let is_test = || {
                graph.test_files.contains(&file.path)
                    || is_test_file_at(policies, &file.language, &file.path)
            };
            if skip_tests && is_test() {
                continue;
            }
            let tokens = file.tokens.iter().copied();
            languages
                .entry(&file.language)
                .or_default()
                .push(ComparedFile {
                    file,
                    tokens: tokens
                        .filter(|token| !(skip_tests && token.in_test))
                        .collect(),
                    rule,
                });
        }
        let mut findings = Vec::new();
        for files in languages.values() {
            let copies = find_copies(files);
            let copies = copies.iter();
            findings.extend(copies.map(|copies| describe(self.id(), files, copies)));
        }
        findings
    }
}

fn find_copies(files: &[ComparedFile<'_>]) -> Vec<Copies> {
    let sequences = |ignore_names: bool| -> Vec<Vec<u64>> {
        let sequence = |file: &ComparedFile| {
            // Copies with other names are only looked for among the files that ask.
            let takes_part = !ignore_names || file.rule.params.ignore_names;
            let tokens = file.tokens.iter().filter(|_| takes_part);
            tokens.map(|token| compared(token, ignore_names)).collect()
        };
        files.iter().map(sequence).collect()
    };
    let mins: BTreeSet<u64> = files
        .iter()
        .map(|file| file.rule.params.min_tokens)
        .collect();
    let mut search = Search::new(files.len());
    // Copies with other names come first, because they include the exact ones.
    for ignore_names in [true, false] {
        let sequences = sequences(ignore_names);
        for min in &mins {
            // Files with a lower limit had their turn, together with all others.
            let takes_part = |file: &ComparedFile| file.rule.params.min_tokens >= *min;
            let sequence = |(file, tokens)| match takes_part(file) {
                true => Vec::as_slice(tokens),
                false => &[],
            };
            let asks = files.iter().map(|file| file.rule.params.min_tokens == *min);
            search.run(&Pass {
                sequences: files.iter().zip(&sequences).map(sequence).collect(),
                asks: asks.collect(),
                min: usize::try_from(*min).unwrap_or(usize::MAX),
                is_table: if ignore_names {
                    is_table_of_shapes
                } else {
                    is_table
                },
            });
        }
    }
    search.finish()
}

fn compared(token: &Token, ignore_names: bool) -> u64 {
    match token.kind {
        TokenKind::Name if ignore_names => ANY_NAME,
        TokenKind::Literal if ignore_names => ANY_LITERAL,
        _ => token.text,
    }
}

fn is_table(block: &[u64]) -> bool {
    different(block) * REPETITION < block.len()
}

fn is_table_of_shapes(block: &[u64]) -> bool {
    different(block) < MIN_SHAPES || !block.contains(&ANY_NAME)
}

fn different(block: &[u64]) -> usize {
    block.iter().collect::<HashSet<_>>().len()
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
    let rules = || copies.places.iter().map(|it| &files[it.0.sequence].rule);
    let is_error = rules().any(|rule| rule.severity == Severity::Error);
    let severity = if is_error {
        Severity::Error
    } else {
        file.rule.severity
    };
    let limit = rules().map(|rule| rule.params.min_tokens).min();
    let mut finding = finding(rule_id, severity, message, path, Some(start), None, None)
        .measured(copies.shared as u64, limit.unwrap_or_default());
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

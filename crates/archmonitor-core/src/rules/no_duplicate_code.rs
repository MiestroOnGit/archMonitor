mod copies;

use super::support::{finding, language_path_rule};
use super::test_paths::is_test_file_at;
use super::Rule;
use crate::config::Severity;
use crate::graph::{ArchGraph, FileTokens, Token};
use crate::policy::{PolicyIndex, ResolvedRule};
use crate::report::{Finding, RelatedLocation};
use archmonitor_plugin_api::{slash_path, LanguageId, TokenKind};
use copies::{Block, Copies, Pass, Variety};
use std::collections::{BTreeMap, BTreeSet};

pub struct NoDuplicateCode;

/// A block with fewer different tokens than one in this many is a table.
const REPETITION: usize = 10;

/// Without names and values, a block with fewer different tokens than this is a table.
/// Even a list of calls such as `a.b(1, 2);` has seven.
const MIN_SHAPES: usize = 6;

/// Without names and values, a block with fewer different pieces than one for this many
/// tokens is a list of similar statements.
const SHAPE_REPETITION: usize = 3;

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
            let key = (file.language.clone(), file.path.clone());
            let is_test = || {
                graph.test_files.contains(&key)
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
    let mins = files.iter().map(|file| file.rule.params.min_tokens);
    let mins: BTreeSet<u64> = mins.collect();
    let modes = [false, true].into_iter();
    let passes = modes.flat_map(|ignore_names| {
        let mins = mins.iter();
        mins.map(move |min| pass(files, ignore_names, *min))
    });
    copies::find(&passes.collect::<Vec<_>>())
}

fn pass(files: &[ComparedFile<'_>], ignore_names: bool, min: u64) -> Pass {
    let sequence = |file: &ComparedFile| {
        // Copies with other names are only looked for among the files that ask.
        let takes_part = !ignore_names || file.rule.params.ignore_names;
        let tokens = file.tokens.iter().filter(|_| takes_part);
        tokens.map(|token| compared(token, ignore_names)).collect()
    };
    let rules = || files.iter().map(|file| &file.rule);
    Pass {
        sequences: files.iter().map(sequence).collect(),
        asks: rules().map(|rule| rule.params.min_tokens <= min).collect(),
        errors: rules()
            .map(|rule| rule.severity == Severity::Error)
            .collect(),
        min: usize::try_from(min).unwrap_or(usize::MAX),
        is_table: if ignore_names {
            is_table_of_shapes
        } else {
            is_table
        },
    }
}

fn compared(token: &Token, ignore_names: bool) -> u64 {
    match token.kind {
        TokenKind::Name if ignore_names => ANY_NAME,
        TokenKind::Literal if ignore_names => ANY_LITERAL,
        _ => token.text,
    }
}

fn is_table(window: &Variety) -> bool {
    window.different_tokens() * REPETITION < window.length()
}

fn is_table_of_shapes(window: &Variety) -> bool {
    window.different_tokens() < MIN_SHAPES
        || window.different_pieces() * SHAPE_REPETITION < window.length()
        || !window.has(ANY_NAME)
}

fn describe(rule_id: &str, files: &[ComparedFile<'_>], copies: &Copies) -> Finding {
    let file_of = |block: &Block| &files[block.sequence];
    let lines = |block: &Block| {
        let tokens = &file_of(block).tokens;
        (tokens[block.start].line, tokens[block.end - 1].line)
    };
    let largest = &copies.largest;
    let file = file_of(largest);
    let (start, end) = lines(largest);
    let limits = copies.others.iter().map(|(block, _)| file_of(block));
    let limits = limits.chain([file]).map(|file| file.rule.params.min_tokens);
    let limit = limits.min().unwrap_or_default();
    let message = format!(
        "{} line(s) with {}",
        end - start + 1,
        shared_with(files, copies)
    );
    let severity = if copies.is_error {
        Severity::Error
    } else {
        Severity::Warn
    };
    let path = Some(file.file.path.clone());
    let mut finding = finding(rule_id, severity, message, path, Some(start), None, None)
        .measured(copies.surplus() as u64, limit);
    let related = copies.others.iter().map(|(block, _)| {
        let (start, end) = lines(block);
        RelatedLocation {
            file: file_of(block).file.path.clone(),
            line: Some(start),
            message: format!("to line {end}"),
        }
    });
    finding.related = related.collect();
    finding
}

/// How many tokens of the largest copy are also where.
fn shared_with(files: &[ComparedFile<'_>], copies: &Copies) -> String {
    let largest = &copies.largest;
    let mut names: Vec<String> = Vec::new();
    // The others share code with one of these.
    for (block, _) in copies.others.iter().filter(|(_, is_direct)| *is_direct) {
        let name = if block.sequence == largest.sequence {
            "the same file".to_string()
        } else {
            slash_path(&files[block.sequence].file.path)
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let names = names.join(", ");
    let surplus = copies.surplus();
    if copies.others.len() == 1 {
        return format!("{surplus} tokens are also in {names}");
    }
    let tokens = largest.tokens;
    format!("{tokens} tokens are also in {names}; the other copies have {surplus} tokens in all")
}

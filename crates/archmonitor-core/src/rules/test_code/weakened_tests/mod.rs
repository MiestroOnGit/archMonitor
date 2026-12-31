//! Compare the tests of two versions, and report those that check less than before.

mod facts;
pub(crate) use facts::unpaired_calls;
#[cfg(test)]
mod tests;

use crate::config::Severity;
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, language_path_rule};
use crate::rules::Rule;
use archmonitor_plugin_api::LanguageId;
use archmonitor_queries::{Answer, Database, Limits, QueryError};
use facts::Touched;
use std::path::Path;

const QUERY: &str = include_str!("weakened_tests.sql");
/// The longest piece of code that a message quotes.
const MAX_QUOTE: usize = 160;

pub(crate) struct WeakenedTests;

impl Rule for WeakenedTests {
    fn id(&self) -> &'static str {
        "weakened_tests"
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let Some(earlier) = &graph.earlier else {
            return Vec::new();
        };
        if !policies.config().turns_on(self.id()) {
            return Vec::new();
        }
        let touched = Touched::between(earlier, graph, policies);
        if touched.is_empty() {
            return Vec::new();
        }
        let severity = |language: &LanguageId, file: &Path| {
            let rule = language_path_rule(policies, language, file, self.id());
            rule.map(|rule| rule.severity)
        };
        match weakened(&touched) {
            Ok(rows) => {
                let rows = rows.iter().filter_map(|row| Weakened::read(row));
                rows.filter_map(|test| {
                    let severity = severity(&test.language, Path::new(test.file))?;
                    let file = Some(test.file.into());
                    Some(finding(
                        self.id(),
                        severity,
                        test.message()?,
                        file,
                        test.line,
                        None,
                        None,
                    ))
                })
                .collect()
            }
            // Without a finding, it would look as if the tests were fine.
            Err(error) => {
                let mut severities = touched.files().filter_map(|(id, file)| severity(id, file));
                let severity = severities.next().unwrap_or(Severity::Off);
                let message = format!("could not compare the tests with the base: {error}");
                vec![finding(
                    self.id(),
                    severity,
                    message,
                    None,
                    None,
                    None,
                    None,
                )]
            }
        }
    }
}

fn weakened(touched: &Touched<'_>) -> Result<Vec<Vec<Answer>>, QueryError> {
    let mut database = Database::new(Limits::default())?;
    touched.add_to(&mut database)?;
    database.run(QUERY)
}

/// One row of the query.
struct Weakened<'a> {
    how: &'a str,
    language: LanguageId,
    file: &'a str,
    /// A test that is gone has none.
    line: Option<u32>,
    name: &'a str,
    detail: &'a str,
}

impl<'a> Weakened<'a> {
    fn read(row: &'a [Answer]) -> Option<Self> {
        let [Answer::Text(how), Answer::Text(language), Answer::Text(file), line, Answer::Text(name), detail] =
            row
        else {
            return None;
        };
        Some(Self {
            how,
            language: LanguageId::new(language),
            file,
            line: match line {
                Answer::Number(line) => u32::try_from(*line).ok(),
                _ => None,
            },
            name,
            detail: match detail {
                Answer::Text(detail) => detail,
                _ => "",
            },
        })
    }

    fn message(&self) -> Option<String> {
        let (name, detail) = (self.name, quote(self.detail));
        Some(match self.how {
            "skipped" => format!("test {name} ran before and is skipped now: {detail}"),
            "stops early" => format!("test {name} now stops early if {detail}"),
            "removed" => {
                format!("test {name} is gone, and the code that it called is still there: {detail}")
            }
            "asserts nothing" => format!("test {name} no longer asserts anything; it had {detail}"),
            "only presence" => {
                format!("test {name} no longer compares a value; it had {detail}")
            }
            "fewer assertions" => format!("test {name} has lost an assertion: {detail}"),
            "cannot fail" => format!("test {name} cannot fail, because it only has {detail}"),
            _ => return None,
        })
    }
}

fn quote(code: &str) -> String {
    match code.char_indices().nth(MAX_QUOTE) {
        Some((end, _)) => format!("{}…", &code[..end]),
        None => code.to_string(),
    }
}

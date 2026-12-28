//! Find files that a change leaves alone, although nearly every commit that edited one of
//! its files edited them too.

mod noise;
mod together;

use crate::config::Severity;
use crate::discovery::{compile_globs, path_excluded};
use crate::graph::ArchGraph;
use crate::history::Past;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, language_path_rule};
use crate::rules::test_code::is_test_file_at;
use crate::rules::Rule;
use archmonitor_plugin_api::{slash_path, LanguageId};
use globset::GlobSet;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use together::{pairs, Pair};

const ID: &str = "missed_edits";

pub(crate) struct MissedEdits;

impl Rule for MissedEdits {
    fn id(&self) -> &'static str {
        ID
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        let Some(earlier) = &graph.earlier else {
            return Vec::new();
        };
        if !policies.config().turns_on(ID) {
            return Vec::new();
        }
        match earlier.history.read() {
            Ok(past) => Project::new(graph, policies).findings(past),
            // Without a finding, it would look as if nothing were missing.
            Err(error) => vec![unreadable(&error)],
        }
    }
}

/// What the config says about the files of the project.
struct Project<'a> {
    policies: &'a PolicyIndex,
    languages: HashMap<&'a Path, &'a LanguageId>,
    excluded: GlobSet,
    /// The language of a file that no frontend reads, such as a translation.
    none: LanguageId,
}

impl<'a> Project<'a> {
    fn new(graph: &'a ArchGraph, policies: &'a PolicyIndex) -> Self {
        let files = graph.files.iter();
        Self {
            policies,
            languages: files.map(|it| (&*it.path, &it.language)).collect(),
            // Loading the config has already refused a glob that does not compile.
            excluded: compile_globs(policies.config()).unwrap_or_default(),
            none: LanguageId::new(""),
        }
    }

    /// One finding for each file that the change may have missed.
    fn findings(&self, past: &Past) -> Vec<Finding> {
        let mut strongest: BTreeMap<PathBuf, Pair> = BTreeMap::new();
        for pair in pairs(past) {
            let Some(pair) = pair.below(&past.project) else {
                continue;
            };
            // Tests are often added or repaired alone.
            let is_test = is_test_file_at(self.policies, self.language(&pair.edited), &pair.edited);
            if is_test || !self.checks(&pair.edited) || !self.checks(&pair.missed) {
                continue;
            }
            let known = strongest.get(&pair.missed);
            if known.is_none_or(|known| pair.is_stronger_than(known)) {
                strongest.insert(pair.missed.clone(), pair);
            }
        }
        strongest.into_values().map(Pair::into_finding).collect()
    }

    fn checks(&self, file: &Path) -> bool {
        !path_excluded(file, &self.excluded)
            && language_path_rule(self.policies, self.language(file), file, ID).is_some()
    }

    fn language(&self, file: &Path) -> &LanguageId {
        self.languages.get(file).copied().unwrap_or(&self.none)
    }
}

impl Pair {
    fn into_finding(self) -> Finding {
        let message = format!(
            "file is not part of the change, but {} of the {} recent commits that edited {} also edited it",
            self.both,
            self.all,
            slash_path(&self.edited)
        );
        warning(message, Some(self.missed))
    }
}

fn unreadable(error: &str) -> Finding {
    Finding {
        remediation: Some("Fix what Git reports, then run the check again.".into()),
        ..warning(format!("could not read the history: {error}"), None)
    }
}

fn warning(message: String, file: Option<PathBuf>) -> Finding {
    finding(ID, Severity::Warn, message, file, None, None, None)
}

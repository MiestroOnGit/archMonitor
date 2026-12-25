//! The code of the files that had copies when the baseline was written.

use crate::config::Growth;
use crate::report::Finding;
use archmonitor_plugin_api::slash_path;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Fingerprints by file. The report has one for each few tokens of a copy.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, String>", into = "BTreeMap<String, String>")]
pub(super) struct CopiedCode(BTreeMap<String, Vec<u32>>);

/// How many digits a fingerprint has in the file.
const DIGITS: usize = 6;

impl CopiedCode {
    pub(super) fn of(findings: &[Finding]) -> Self {
        // Two findings can have the same copy.
        let mut places: BTreeMap<String, BTreeSet<(usize, u32)>> = BTreeMap::new();
        let code = |finding: &'_ Finding| {
            finding
                .copied_code
                .clone()
                .into_iter()
                .chain(finding.joined_code.clone())
        };
        for (file, code) in findings.iter().flat_map(code) {
            places.entry(slash_path(&file)).or_default().extend(code);
        }
        let places = places.into_iter();
        Self(
            places
                .map(|(file, code)| (file, code.into_iter().map(|(_, print)| print).collect()))
                .collect(),
        )
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Take over what `other` has more of.
    pub(super) fn add(&mut self, other: &Self) {
        for (file, prints) in &other.0 {
            let own = self.0.entry(file.clone()).or_default();
            let mut known = counted(own);
            let more = prints.iter().filter(|print| !take(&mut known, **print));
            own.extend(more);
        }
    }

    /// Whether each file of a finding about copies had its code before, but for as much
    /// as `growth` allows.
    pub(super) fn has_all_of(&self, finding: &Finding, growth: Growth) -> bool {
        let mut files = finding.copied_code.iter();
        !finding.copied_code.is_empty()
            && files.all(|(file, code)| {
                let Some(recorded) = self.0.get(&slash_path(file)) else {
                    return false;
                };
                let mut known = counted(recorded);
                let new = code.iter().filter(|(_, print)| !take(&mut known, *print));
                let new = new.count() as u64;
                match growth {
                    Growth::Any => new == 0 || new < code.len() as u64,
                    Growth::Percent(percent) => new * 100 <= code.len() as u64 * percent,
                }
            })
    }
}

fn counted(prints: &[u32]) -> HashMap<u32, usize> {
    let mut counts = HashMap::new();
    for print in prints {
        *counts.entry(*print).or_default() += 1;
    }
    counts
}

/// Use up one of the fingerprints, if there is one.
fn take(counts: &mut HashMap<u32, usize>, print: u32) -> bool {
    let count = counts.get_mut(&print).filter(|count| **count > 0);
    count.map(|count| *count -= 1).is_some()
}

impl From<CopiedCode> for BTreeMap<String, String> {
    fn from(code: CopiedCode) -> Self {
        let files = code.0.into_iter();
        let written =
            |prints: Vec<u32>| prints.iter().map(|it| format!("{it:0DIGITS$x}")).collect();
        files
            .map(|(file, prints)| (file, written(prints)))
            .collect()
    }
}

impl From<BTreeMap<String, String>> for CopiedCode {
    /// What is no fingerprint accepts nothing.
    fn from(files: BTreeMap<String, String>) -> Self {
        let read = |text: String| -> Vec<u32> {
            let digits = text.as_bytes().chunks(DIGITS);
            let digits = digits.filter_map(|it| std::str::from_utf8(it).ok());
            digits
                .filter_map(|it| u32::from_str_radix(it, 16).ok())
                .collect()
        };
        let files = files.into_iter();
        Self(files.map(|(file, text)| (file, read(text))).collect())
    }
}

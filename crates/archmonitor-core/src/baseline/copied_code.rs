//! The code of the files that had copies when the baseline was written.

use crate::config::Growth;
use crate::report::Finding;
use archmonitor_plugin_api::slash_path;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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

    /// How often each file has each fingerprint.
    pub(super) fn counts(&self) -> HashMap<String, HashMap<u32, usize>> {
        let files = self.0.iter();
        files
            .map(|(file, prints)| (file.clone(), counted(prints)))
            .collect()
    }
}

/// How many percent of a finding may be new, also where `growth` allows more. A copy with
/// more new code than that is another one, and not one that grew.
const MOST: u64 = 10;

/// The recorded code of each file, as far as no accepted finding has it.
pub(super) struct KnownCode {
    left: HashMap<String, HashMap<u32, usize>>,
    /// Where the accepted findings have theirs. Two of them can have the same copy.
    in_use: HashMap<String, HashSet<usize>>,
    /// How many percent of a copy may be new.
    allowance: u64,
}

impl KnownCode {
    pub(super) fn new(recorded: &CopiedCode, growth: Growth) -> Self {
        Self {
            left: recorded.counts(),
            in_use: HashMap::new(),
            allowance: match growth {
                Growth::Any => MOST,
                Growth::Percent(percent) => percent.min(MOST),
            },
        }
    }

    /// How many percent of a finding are new, rounded up, in the file with the most.
    pub(super) fn percent_new(&self, finding: &Finding) -> u64 {
        let files = finding.copied_code.iter();
        let percent = files.map(|(file, code)| {
            let new = self.not_in_use(&slash_path(file), code).0;
            (new as u64 * 100).div_ceil(code.len().max(1) as u64)
        });
        percent.max().unwrap_or(100)
    }

    /// Whether a finding can be recorded code that has changed. In each file, it has half
    /// of what no other one has, or half of its own code is known.
    pub(super) fn is_changed(&self, finding: &Finding) -> bool {
        let mut files = finding.copied_code.iter();
        files.all(|(file, code)| {
            let file = slash_path(file);
            let known = self.not_in_use(&file, code).1;
            let left = self.left.get(&file).map_or(0, |it| it.values().sum());
            known > 0 && known * 2 >= code.len().min(left)
        })
    }

    pub(super) fn accepts(&self, finding: &Finding) -> bool {
        self.percent_new(finding) <= self.allowance
    }

    /// Leave the code of an accepted finding to no other one.
    pub(super) fn take(&mut self, finding: &Finding) {
        for (file, code) in &finding.copied_code {
            let file = slash_path(file);
            for (print, count) in self.counts_not_in_use(&file, code) {
                let known = self.left.get_mut(&file).and_then(|it| it.get_mut(&print));
                known
                    .into_iter()
                    .for_each(|it| *it = it.saturating_sub(count));
            }
            let places = code.iter().map(|(place, _)| *place);
            self.in_use.entry(file).or_default().extend(places);
        }
    }

    /// How much of `code` that no accepted finding has is new, and how much is known.
    fn not_in_use(&self, file: &str, code: &[(usize, u32)]) -> (usize, usize) {
        let left = self.left.get(file);
        let left = |print: u32| left.and_then(|left| left.get(&print)).copied().unwrap_or(0);
        let counts = self.counts_not_in_use(file, code).into_iter();
        let parts = counts.map(|(print, count)| (count, count.min(left(print))));
        parts.fold((0, 0), |(new, known), (count, same)| {
            (new + count - same, known + same)
        })
    }

    /// How often `code` has each fingerprint where no accepted finding has it.
    fn counts_not_in_use(&self, file: &str, code: &[(usize, u32)]) -> HashMap<u32, usize> {
        let in_use = self.in_use.get(file);
        let is_in_use = |place: &usize| in_use.is_some_and(|places| places.contains(place));
        let mut counts = HashMap::new();
        for (_, print) in code.iter().filter(|(place, _)| !is_in_use(place)) {
            *counts.entry(*print).or_default() += 1;
        }
        counts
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

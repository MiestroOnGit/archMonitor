//! Which findings the entries of a baseline accept.

use super::copied_code::{CopiedCode, KnownCode};
use super::records::Records;
use super::{Baseline, BaselineEntry, FindingKey};
use crate::config::Growth;
use crate::graph::FunctionNames;
use crate::report::{Change, Finding};
use std::collections::{BTreeMap, BTreeSet};

static NO_FUNCTIONS: FunctionNames = FunctionNames::NONE;

pub(super) struct AcceptedFindings<'a> {
    pub(super) remaining: BTreeMap<&'a FindingKey, Records>,
    pub(super) known_code: KnownCode,
    /// The functions that the code has now.
    pub(super) functions: &'a FunctionNames,
    /// The keys whose records are about functions that got better.
    pub(super) improved: BTreeSet<&'a FindingKey>,
    growth: Growth,
    /// How a message names the value that a finding had.
    describe: fn(u64) -> String,
    /// Accepted findings whose value an older baseline did not record.
    without_value: usize,
    /// For each finding, the value that accepts it.
    recorded: Vec<Option<u64>>,
}

impl<'a> AcceptedFindings<'a> {
    pub(super) fn new(
        entries: &[&'a BaselineEntry],
        copied_code: &CopiedCode,
        growth: Growth,
    ) -> Self {
        let remaining = entries
            .iter()
            .map(|entry| (&entry.key, Records::new(entry, growth)));
        Self {
            remaining: remaining.collect(),
            known_code: KnownCode::new(copied_code, growth),
            functions: &NO_FUNCTIONS,
            improved: BTreeSet::new(),
            growth,
            describe: |value| format!(", and the baseline accepted {value}"),
            without_value: 0,
            recorded: Vec::new(),
        }
    }

    /// Accept what the code had `before` a change. A finding may grow from there, but
    /// where a baseline has `recorded` its value, only as far as from that one, and not at
    /// all once it is better than recorded.
    /// Small changes do not add up then, and none has to repair what was already
    /// beyond the allowance.
    pub(super) fn before_change(
        before: &'a Baseline,
        recorded: &[BaselineEntry],
        growth: Growth,
    ) -> Self {
        let recorded: BTreeMap<&FindingKey, &BaselineEntry> =
            recorded.iter().map(|entry| (&entry.key, entry)).collect();
        let entries: Vec<_> = before.findings.iter().collect();
        let mut accepted = Self::new(&entries, &before.copied_code, growth);
        accepted.describe = |value| format!(", and it was {value} before this change");
        for (key, records) in &mut accepted.remaining {
            if let Some(entry) = recorded.get(key) {
                records.hold_to(entry, growth);
            }
        }
        accepted
    }

    /// Say for each finding whether the baseline accepts it. One that got too bad
    /// names the recorded value in its message.
    pub(super) fn accept(&mut self, findings: &mut [Finding]) -> Vec<bool> {
        self.recorded = vec![None; findings.len()];
        let mut accepted = vec![false; findings.len()];
        let mut found: BTreeMap<FindingKey, Vec<usize>> = BTreeMap::new();
        for (index, finding) in findings.iter().enumerate() {
            let key = FindingKey::new(finding);
            found.entry(key).or_default().push(index);
        }
        let mut unknown = Vec::new();
        // Findings about copies that no record of the same files allows.
        let mut open: BTreeMap<&FindingKey, Vec<usize>> = BTreeMap::new();
        for (key, indexes) in &found {
            if !key.places.is_empty() {
                open.insert(
                    key,
                    self.accept_copies(key, indexes, findings, &mut accepted),
                );
                continue;
            }
            let Some(mut records) = self.remaining.get_mut(key).map(std::mem::take) else {
                unknown.extend(indexes.iter().map(|index| (key, *index)));
                continue;
            };
            let worse = self.accept_by(&mut records, indexes, findings, &mut accepted);
            self.name_recorded(&mut records, &worse, findings);
            if let Some(left) = self.remaining.get_mut(key) {
                *left = records;
            }
        }
        let found_of = |key: &FindingKey| found.get(key).map_or(0, Vec::len);
        self.keep_improved(found_of);
        self.accept_moved(&unknown, findings, &mut accepted);
        self.accept_known_code(&open, findings, &mut accepted);
        accepted
    }

    /// The values that the baseline recorded for the findings it accepted.
    pub(super) fn recorded(&self) -> &[Option<u64>] {
        &self.recorded
    }

    /// Accept the findings that `records` allows, and return those that got worse.
    pub(super) fn accept_by(
        &mut self,
        records: &mut Records,
        indexes: &[usize],
        findings: &[Finding],
        accepted: &mut [bool],
    ) -> Vec<usize> {
        let mut left = take_records(records, findings, indexes, &mut self.recorded);
        // The rest can have records from an older baseline, which have no value.
        let unmeasured = left.len().min(records.unmeasured);
        records.unmeasured -= unmeasured;
        for index in left.drain(..unmeasured) {
            accepted[index] = true;
            self.without_value += usize::from(findings[index].value.is_some());
        }
        for index in indexes {
            accepted[*index] |= self.recorded[*index].is_some();
        }
        left
    }

    /// Let the findings that no record allows name the ones that are left. Returns those
    /// that got one.
    pub(super) fn name_recorded(
        &self,
        records: &mut Records,
        worse: &[usize],
        findings: &mut [Finding],
    ) -> Vec<usize> {
        let mut worse: Vec<usize> = worse.to_vec();
        worse.sort_by_key(|index| records.badness(findings[*index].value.unwrap_or(0)));
        worse.reverse();
        worse.truncate(records.values.len());
        for index in &worse {
            if let Some(recorded) = records.take_worst() {
                findings[*index]
                    .message
                    .push_str(&(self.describe)(recorded));
                findings[*index].change = Some(Change::Worse);
            }
        }
        worse
    }

    pub(super) fn notes(&self) -> Vec<String> {
        let fixed: usize = self.remaining.values().map(Records::left).sum();
        let mut notes = Vec::new();
        if fixed > 0 {
            notes.push(format!(
                "{fixed} baseline finding(s) no longer occur; run `archmonitor baseline` to drop them"
            ));
        }
        if self.without_value > 0 && self.growth != Growth::Any {
            notes.push(format!(
                "{} baseline finding(s) have no recorded value and may keep growing; run `archmonitor baseline` to record it",
                self.without_value
            ));
        }
        notes
    }
}

/// Give the findings the records that allow them. Returns those that got none.
fn take_records(
    records: &mut Records,
    findings: &[Finding],
    indexes: &[usize],
    recorded: &mut [Option<u64>],
) -> Vec<usize> {
    let measured = indexes.iter().filter_map(|index| {
        let value = findings[*index].value?;
        Some((*index, value))
    });
    let (measured, values): (Vec<usize>, Vec<u64>) = measured.unzip();
    for (index, value) in measured.into_iter().zip(records.assign(&values)) {
        recorded[index] = value;
    }
    let left = indexes.iter().copied();
    left.filter(|index| recorded[*index].is_none()).collect()
}

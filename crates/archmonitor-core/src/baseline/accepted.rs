//! Which findings the entries of a baseline accept.

use super::records::Records;
use super::{BaselineEntry, FindingKey};
use crate::config::Growth;
use crate::report::{Change, Finding};
use std::collections::BTreeMap;

pub(super) struct AcceptedFindings<'a> {
    remaining: BTreeMap<&'a FindingKey, Records>,
    growth: Growth,
    /// How a message names the value that a finding had.
    describe: fn(u64) -> String,
    /// Accepted findings whose value an older baseline did not record.
    without_value: usize,
    /// For each finding, the value that accepts it.
    recorded: Vec<Option<u64>>,
}

impl<'a> AcceptedFindings<'a> {
    pub(super) fn new(entries: &[&'a BaselineEntry], growth: Growth) -> Self {
        let remaining = entries
            .iter()
            .map(|entry| (&entry.key, Records::new(entry, growth)));
        Self {
            remaining: remaining.collect(),
            growth,
            describe: |value| format!(", and the baseline accepted {value}"),
            without_value: 0,
            recorded: Vec::new(),
        }
    }

    /// Accept what the code had `before` a change. A finding may grow from there, but
    /// where a baseline has `recorded` its value, only as far as from that one.
    /// Small changes do not add up then, and none has to repair what was already
    /// beyond the allowance.
    pub(super) fn before_change(
        before: &'a [BaselineEntry],
        recorded: &[BaselineEntry],
        growth: Growth,
    ) -> Self {
        let recorded: BTreeMap<&FindingKey, &BaselineEntry> =
            recorded.iter().map(|entry| (&entry.key, entry)).collect();
        let mut accepted = Self::new(&before.iter().collect::<Vec<_>>(), growth);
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
        for (key, indexes) in &found {
            let Some(records) = self.remaining.get_mut(key) else {
                unknown.extend(indexes.iter().map(|index| (key, *index)));
                continue;
            };
            let left = take_records(records, findings, indexes, &mut self.recorded);
            self.accept_unmeasured(key, &left, findings, &mut accepted);
            self.name_recorded(key, &left, findings, &accepted);
        }
        for (accepted, recorded) in accepted.iter_mut().zip(&self.recorded) {
            *accepted |= recorded.is_some();
        }
        for (key, index) in unknown {
            accepted[index] = if key.places.is_empty() {
                self.accept_moved(key, index, &findings[index], &found)
            } else {
                self.accept_fewer_copies(key, index, &findings[index])
            };
        }
        accepted
    }

    /// The values that the baseline recorded for the findings it accepted.
    pub(super) fn recorded(&self) -> &[Option<u64>] {
        &self.recorded
    }

    /// Accept findings by entries without a value.
    fn accept_unmeasured(
        &mut self,
        key: &FindingKey,
        left: &[usize],
        findings: &[Finding],
        accepted: &mut [bool],
    ) {
        let Some(records) = self.remaining.get_mut(key) else {
            return;
        };
        for index in left.iter().take(records.unmeasured) {
            accepted[*index] = true;
            self.without_value += usize::from(findings[*index].value.is_some());
        }
        records.unmeasured = records.unmeasured.saturating_sub(left.len());
    }

    /// Let the findings that no record allows name the ones that are left.
    fn name_recorded(
        &mut self,
        key: &FindingKey,
        left: &[usize],
        findings: &mut [Finding],
        accepted: &[bool],
    ) {
        let Some(records) = self.remaining.get_mut(key) else {
            return;
        };
        let mut worse: Vec<usize> = left.to_vec();
        worse.retain(|index| !accepted[*index]);
        worse.sort_by_key(|index| records.badness(findings[*index].value.unwrap_or(0)));
        for index in worse.into_iter().rev() {
            if let Some(recorded) = records.take_worst() {
                findings[index].message.push_str(&(self.describe)(recorded));
                findings[index].change = Some(Change::Worse);
            }
        }
    }

    /// Accept a function whose class was renamed, by the record of a class that has no
    /// such function any more. An older baseline does not name classes at all.
    fn accept_moved(
        &mut self,
        key: &FindingKey,
        index: usize,
        finding: &Finding,
        found: &BTreeMap<FindingKey, Vec<usize>>,
    ) -> bool {
        let first = FindingKey {
            scope: None,
            ..key.clone()
        };
        let candidates = self.remaining.range_mut::<FindingKey, _>(first..);
        let mut same: Vec<_> = candidates
            .take_while(|(other, _)| other.is_like(key))
            .map(|(other, records)| (!found.contains_key(*other), records))
            .collect();
        let tightest = finding.value.and_then(|value| {
            let gone = same.iter_mut().filter(|(is_gone, _)| *is_gone);
            let fitting = gone.filter_map(|(_, records)| {
                let at = records.tightest(value)?;
                Some((records.badness(records.values[at].value), at, records))
            });
            fitting.min_by_key(|(badness, _, _)| *badness)
        });
        if let Some((_, at, records)) = tightest {
            self.recorded[index] = Some(records.values.remove(at).value);
            return true;
        }
        let unmeasured = same.iter_mut().find(|(_, records)| records.unmeasured > 0);
        if let Some((_, records)) = unmeasured {
            records.unmeasured -= 1;
            self.without_value += usize::from(finding.value.is_some());
            return true;
        }
        false
    }

    /// Accept duplicate code that had more copies when it was recorded.
    fn accept_fewer_copies(&mut self, key: &FindingKey, index: usize, finding: &Finding) -> bool {
        let Some(value) = finding.value else {
            return false;
        };
        let entries = self.remaining.iter_mut();
        let mut wider = entries.filter(|(other, _)| other.has_the_places_of(key));
        let recorded = wider.find_map(|(_, records)| records.take(value));
        self.recorded[index] = recorded.map(|recorded| recorded.value);
        recorded.is_some()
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

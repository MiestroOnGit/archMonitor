//! Which findings the entries of a baseline accept.

use super::lost_copies::LostCopies;
use super::records::{Recorded, Records};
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
        self.accept_lost_copies(findings, &found);
        let mut unknown = Vec::new();
        for (key, indexes) in &found {
            let Some(records) = self.remaining.get_mut(key) else {
                unknown.extend(indexes.iter().map(|index| (key, *index)));
                continue;
            };
            let mut indexes = indexes.clone();
            indexes.retain(|index| self.recorded[*index].is_none());
            let left = take_records(records, findings, &indexes, &mut self.recorded);
            self.accept_unmeasured(key, &left, findings, &mut accepted);
            self.name_recorded(key, &left, findings, &accepted);
        }
        for (accepted, recorded) in accepted.iter_mut().zip(&self.recorded) {
            *accepted |= recorded.is_some();
        }
        for (key, index) in unknown {
            if key.places.is_empty() {
                accepted[index] = self.accept_moved(key, index, &findings[index], &found);
            }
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
    fn accept_lost_copies(
        &mut self,
        findings: &[Finding],
        found: &BTreeMap<FindingKey, Vec<usize>>,
    ) {
        let gone = self.remaining.iter();
        let gone = gone.filter(|(key, _)| !key.places.is_empty() && !found.contains_key(*key));
        let mut lost: Vec<LostCopies> = gone
            .flat_map(|(key, records)| {
                let values = records.values.iter();
                values.map(|recorded| LostCopies::new(key, *recorded))
            })
            .collect();
        if lost.is_empty() {
            return;
        }
        for (key, indexes) in found.iter().filter(|(key, _)| !key.places.is_empty()) {
            let mut own = self.remaining.get_mut(key);
            let mut worst_first: Vec<(u64, usize)> = indexes
                .iter()
                .filter_map(|index| Some((findings[*index].value?, *index)))
                .collect();
            worst_first.sort_unstable_by(|left, right| right.cmp(left));
            for (value, index) in worst_first {
                let recorded = own.as_mut().and_then(|records| records.take(value));
                let recorded = recorded.or_else(|| take_lost(&mut lost, key, value));
                self.recorded[index] = recorded.map(|recorded| recorded.value);
            }
        }
        for used in lost.iter().filter(|it| !it.is_unused()) {
            let Some(records) = self.remaining.get_mut(used.key) else {
                continue;
            };
            let values = &mut records.values;
            let at = values.iter().position(|it| *it == used.recorded);
            at.map(|at| values.remove(at));
        }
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

/// The tightest record of more copies that still accepts this value.
fn take_lost(lost: &mut [LostCopies], key: &FindingKey, value: u64) -> Option<Recorded> {
    let fitting = lost.iter_mut().filter(|it| it.allows(&key.places, value));
    let tightest = fitting.min_by_key(|it| it.recorded.allowed)?;
    tightest.take(value);
    Some(tightest.recorded)
}

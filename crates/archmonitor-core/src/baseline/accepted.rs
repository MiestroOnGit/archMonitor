//! Which findings the entries of a baseline accept.

use super::{BaselineEntry, FindingKey};
use crate::config::Growth;
use crate::report::Finding;
use std::collections::BTreeMap;

/// What is left of one entry while findings are taken from it.
struct Remaining {
    /// Findings without a recorded value.
    unmeasured: usize,
    values: Vec<u64>,
}

pub(super) struct AcceptedFindings<'a> {
    remaining: BTreeMap<&'a FindingKey, Remaining>,
    growth: Growth,
    /// Accepted findings whose value an older baseline did not record.
    without_value: usize,
}

impl<'a> AcceptedFindings<'a> {
    pub(super) fn new(entries: &[&'a BaselineEntry], growth: Growth) -> Self {
        let remaining = entries.iter().map(|entry| {
            let remaining = Remaining {
                unmeasured: entry.count.saturating_sub(entry.values.len()),
                values: entry.values.clone(),
            };
            (&entry.key, remaining)
        });
        Self {
            remaining: remaining.collect(),
            growth,
            without_value: 0,
        }
    }

    /// Say for each finding whether the baseline accepts it. One that got too bad
    /// names the recorded value in its message.
    pub(super) fn accept(&mut self, findings: &mut [Finding]) -> Vec<bool> {
        let mut accepted = vec![false; findings.len()];
        let mut order: Vec<usize> = (0..findings.len()).collect();
        // Several functions of a file may share a name. The best one takes the
        // tightest record that fits, so that as many as possible are accepted.
        order.sort_by_key(|index| badness(&findings[*index]));
        let mut worse = Vec::new();
        for index in order {
            let finding = &findings[index];
            let Some(remaining) = self.remaining.get_mut(&FindingKey::new(finding)) else {
                continue;
            };
            if remaining.take(finding, self.growth) {
                accepted[index] = true;
            } else if remaining.unmeasured > 0 {
                remaining.unmeasured -= 1;
                self.without_value += usize::from(finding.value.is_some());
                accepted[index] = true;
            } else {
                worse.push(index);
            }
        }
        for index in worse.into_iter().rev() {
            let finding = &mut findings[index];
            let remaining = self.remaining.get_mut(&FindingKey::new(finding));
            if let Some(recorded) = remaining.and_then(|item| item.take_worst(finding)) {
                let recorded = format!(", and the baseline accepted {recorded}");
                finding.message.push_str(&recorded);
            }
        }
        accepted
    }

    pub(super) fn notes(&self) -> Vec<String> {
        let left = self.remaining.values();
        let fixed: usize = left.map(|item| item.unmeasured + item.values.len()).sum();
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

impl Remaining {
    /// Use up the tightest recorded value that allows this finding.
    fn take(&mut self, finding: &Finding, growth: Growth) -> bool {
        let Some(value) = finding.value else {
            return false;
        };
        let lower_is_worse = lower_is_worse(finding);
        let fits = |recorded: &u64| growth.allows(*recorded, value, lower_is_worse);
        let found = if lower_is_worse {
            self.values.iter().rposition(fits)
        } else {
            self.values.iter().position(fits)
        };
        found.map(|index| self.values.remove(index)).is_some()
    }

    /// Use up the worst recorded value that is left.
    fn take_worst(&mut self, finding: &Finding) -> Option<u64> {
        if lower_is_worse(finding) && !self.values.is_empty() {
            return Some(self.values.remove(0));
        }
        self.values.pop()
    }
}

/// Whether the finding breaks a minimum.
fn lower_is_worse(finding: &Finding) -> bool {
    finding.value < finding.limit
}

fn badness(finding: &Finding) -> u64 {
    let value = finding.value.unwrap_or(0);
    if lower_is_worse(finding) {
        u64::MAX - value
    } else {
        value
    }
}

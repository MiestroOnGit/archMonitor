//! Which findings the entries of a baseline accept.

use super::{BaselineEntry, FindingKey};
use crate::config::Growth;
use crate::report::{Change, Finding};
use std::collections::BTreeMap;

/// What is left of one entry while findings are taken from it.
#[derive(Default)]
struct Remaining {
    /// Findings without a recorded value.
    unmeasured: usize,
    /// In ascending order.
    values: Vec<Recorded>,
}

/// One value that a finding had, and the worst that it may have now.
#[derive(Clone, Copy)]
struct Recorded {
    value: u64,
    allowed: u64,
}

pub(super) struct AcceptedFindings<'a> {
    remaining: BTreeMap<&'a FindingKey, Remaining>,
    growth: Growth,
    /// How a message names the value that a finding had.
    describe: fn(u64) -> String,
    /// Accepted findings whose value an older baseline did not record.
    without_value: usize,
}

impl<'a> AcceptedFindings<'a> {
    pub(super) fn new(entries: &[&'a BaselineEntry], growth: Growth) -> Self {
        let remaining = entries.iter().map(|entry| {
            let remaining = Remaining {
                unmeasured: entry.count.saturating_sub(entry.values.len()),
                values: recorded_values(entry, growth),
            };
            (&entry.key, remaining)
        });
        Self {
            remaining: remaining.collect(),
            growth,
            describe: |value| format!(", and the baseline accepted {value}"),
            without_value: 0,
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
        for (key, remaining) in &mut accepted.remaining {
            if let Some(entry) = recorded.get(key) {
                remaining.hold_to(entry, growth);
            }
        }
        accepted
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
            if remaining.take(finding) {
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
                finding.message.push_str(&(self.describe)(recorded));
                finding.change = Some(Change::Worse);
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
    /// Measure the allowance from the values in `entry`, paired from the highest
    /// down. The value that a finding has already is always allowed.
    fn hold_to(&mut self, entry: &BaselineEntry, growth: Growth) {
        let is_minimum = entry.key.breaks_a_minimum();
        let anchors = entry.values.iter().rev();
        for (now, anchor) in self.values.iter_mut().rev().zip(anchors) {
            let allowed = growth.worst(*anchor, is_minimum);
            now.allowed = if is_minimum {
                allowed.min(now.value)
            } else {
                allowed.max(now.value)
            };
        }
    }

    /// Use up the tightest recorded value that allows this finding.
    fn take(&mut self, finding: &Finding) -> bool {
        let Some(value) = finding.value else {
            return false;
        };
        let lower_is_worse = lower_is_worse(finding);
        let fits = |recorded: &Recorded| {
            if lower_is_worse {
                value >= recorded.allowed
            } else {
                value <= recorded.allowed
            }
        };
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
            return Some(self.values.remove(0).value);
        }
        self.values.pop().map(|recorded| recorded.value)
    }
}

fn recorded_values(entry: &BaselineEntry, growth: Growth) -> Vec<Recorded> {
    let recorded = |value: &u64| Recorded {
        value: *value,
        allowed: growth.worst(*value, entry.key.breaks_a_minimum()),
    };
    entry.values.iter().map(recorded).collect()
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

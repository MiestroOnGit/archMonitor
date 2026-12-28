//! The values that a baseline recorded for findings with the same name, and which
//! finding each of them stands for.

use super::BaselineEntry;
use crate::config::Growth;

/// What is left of one entry while findings are taken from it.
#[derive(Default)]
pub(super) struct Records {
    /// Findings without a recorded value.
    pub(super) unmeasured: usize,
    /// From the best to the worst.
    pub(super) values: Vec<Recorded>,
    pub(super) lower_is_worse: bool,
}

/// One value that a finding had, and the worst that it may have now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Recorded {
    pub(super) value: u64,
    pub(super) allowed: u64,
}

impl Records {
    pub(super) fn new(entry: &BaselineEntry, growth: Growth) -> Self {
        let lower_is_worse = entry.key.breaks_a_minimum();
        let recorded = |value: &u64| Recorded {
            value: *value,
            allowed: growth.worst(*value, lower_is_worse),
        };
        let mut values: Vec<Recorded> = entry.values.iter().map(recorded).collect();
        // Somebody may have merged the file by hand.
        values.sort_by_key(|recorded| badness(recorded.value, lower_is_worse));
        Self {
            unmeasured: entry.count.saturating_sub(entry.values.len()),
            values,
            lower_is_worse,
        }
    }

    /// Measure the allowance from the values in `entry`, paired from the worst on.
    /// The value that a finding has already is always allowed. One that is better than its
    /// record is the new limit, or the finding could climb back to where it was.
    pub(super) fn hold_to(&mut self, entry: &BaselineEntry, growth: Growth) {
        let anchors = Self::new(entry, growth).values;
        for (now, anchor) in self.values.iter_mut().rev().zip(anchors.iter().rev()) {
            let has_improved = badness(now.value, self.lower_is_worse)
                < badness(anchor.value, self.lower_is_worse);
            now.allowed = if has_improved && growth != Growth::Any {
                now.value
            } else if self.lower_is_worse {
                anchor.allowed.min(now.value)
            } else {
                anchor.allowed.max(now.value)
            };
        }
    }

    pub(super) fn left(&self) -> usize {
        self.unmeasured + self.values.len()
    }

    /// Order values from the best to the worst.
    pub(super) fn badness(&self, value: u64) -> u64 {
        badness(value, self.lower_is_worse)
    }

    /// Take over everything that `other` has.
    pub(super) fn absorb(&mut self, other: &mut Self) {
        let other = std::mem::take(other);
        self.lower_is_worse |= other.lower_is_worse;
        self.unmeasured += other.unmeasured;
        self.values.extend(other.values);
        let lower_is_worse = self.lower_is_worse;
        self.values
            .sort_by_key(|recorded| badness(recorded.value, lower_is_worse));
    }

    /// Use up a record for each of the `found` values that one allows, and return the
    /// recorded ones. As many findings as possible get a record. Among the ways to do
    /// that, unchanged ones keep their own, so that the report names those that changed.
    pub(super) fn assign(&mut self, found: &[u64]) -> Vec<Option<u64>> {
        let mut order: Vec<usize> = (0..found.len()).collect();
        order.sort_by_key(|index| self.badness(found[*index]));
        let sorted: Vec<u64> = order.iter().map(|at| self.badness(found[*at])).collect();
        let mut shortage = self.shortage(&sorted);
        let most = shortage.iter().copied().max().unwrap_or(0).max(0);
        let mut assigned = vec![None; found.len()];
        let mut changed = Vec::new();
        for (rank, index) in order.into_iter().enumerate() {
            let value = found[index];
            let same = |recorded: &Recorded| recorded.value == value;
            let Some(at) = self.values.iter().position(same) else {
                changed.push(index);
                continue;
            };
            // The record is missing from now on for the worse values that it allows.
            let end = self.badness(self.values[at].allowed);
            let worse = sorted.partition_point(|other| *other <= sorted[rank]);
            let allowed = sorted.partition_point(|other| *other <= end).max(worse);
            let affected = &mut shortage[worse..allowed];
            if affected.iter().any(|short| *short >= most) {
                changed.push(index);
                continue;
            }
            affected.iter_mut().for_each(|short| *short += 1);
            self.values.remove(at);
            assigned[index] = Some(value);
        }
        for index in changed {
            assigned[index] = self.take(found[index]).map(|recorded| recorded.value);
        }
        assigned
    }

    /// For each of the values, sorted by badness, how many more findings are at least as
    /// bad than there are records that allow it. The highest of these numbers is how many
    /// findings must stay without a record.
    fn shortage(&self, sorted: &[u64]) -> Vec<i64> {
        let allowed = self.values.iter().map(|it| self.badness(it.allowed));
        let mut allowed: Vec<u64> = allowed.collect();
        allowed.sort_unstable();
        let shortage = sorted.iter().map(|value| {
            let findings = sorted.len() - sorted.partition_point(|other| other < value);
            let records = allowed.len() - allowed.partition_point(|other| other < value);
            findings as i64 - records as i64
        });
        shortage.collect()
    }

    /// The tightest record that allows a value. After `hold_to`, a worse one can
    /// allow less.
    pub(super) fn tightest(&self, value: u64) -> Option<usize> {
        let records = self.values.iter().enumerate();
        let fitting = records.filter(|(_, recorded)| {
            if self.lower_is_worse {
                value >= recorded.allowed
            } else {
                value <= recorded.allowed
            }
        });
        let tightest = fitting.min_by_key(|(_, recorded)| self.badness(recorded.allowed));
        tightest.map(|(at, _)| at)
    }

    pub(super) fn take(&mut self, value: u64) -> Option<Recorded> {
        self.tightest(value).map(|at| self.values.remove(at))
    }

    /// Use up the worst recorded value that is left.
    pub(super) fn take_worst(&mut self) -> Option<u64> {
        self.values.pop().map(|recorded| recorded.value)
    }
}

fn badness(value: u64, lower_is_worse: bool) -> u64 {
    if lower_is_worse {
        u64::MAX - value
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(values: &[u64]) -> Records {
        let recorded = |value: &u64| Recorded {
            value: *value,
            allowed: Growth::default().worst(*value, false),
        };
        Records {
            values: values.iter().map(recorded).collect(),
            ..Records::default()
        }
    }

    #[test]
    fn an_unchanged_value_keeps_its_own_record() {
        let mut two = records(&[20, 200]);
        assert_eq!(two.assign(&[23, 200]), [None, Some(200)]);
        assert_eq!(two.take_worst(), Some(20));
        let mut three = records(&[20, 200]);
        assert_eq!(three.assign(&[20, 20, 200]), [Some(20), None, Some(200)]);
        assert_eq!(three.take_worst(), None);
    }

    #[test]
    fn a_worse_record_can_allow_less() {
        let mut held = records(&[100, 101]);
        held.values[1].allowed = 101;
        assert_eq!(held.assign(&[101, 105]), [Some(101), Some(100)]);
        let mut held = records(&[100, 101]);
        held.values[1].allowed = 101;
        assert_eq!(held.assign(&[99, 105]), [Some(101), Some(100)]);
    }

    #[test]
    fn as_many_values_as_possible_get_a_record() {
        let mut shifted = records(&[95, 100]);
        assert_eq!(shifted.assign(&[100, 108]), [Some(95), Some(100)]);
    }

    /// The best assignment by trying all of them.
    fn most_with_a_record(records: &[Recorded], found: &[u64]) -> usize {
        let Some((value, others)) = found.split_first() else {
            return 0;
        };
        let without = most_with_a_record(records, others);
        let allowing = (0..records.len()).filter(|at| *value <= records[*at].allowed);
        let with = allowing.map(|at| {
            let mut left = records.to_vec();
            left.remove(at);
            1 + most_with_a_record(&left, others)
        });
        with.max().unwrap_or(0).max(without)
    }

    #[test]
    fn no_other_assignment_accepts_more() {
        let choices = [95, 100, 104, 110, 115];
        let mut case = 0_usize;
        while case < 5_usize.pow(6) {
            let mut digits = case;
            let numbers = [(); 6].map(|()| {
                let digit = digits % 5;
                digits /= 5;
                choices[digit]
            });
            let (recorded, found) = numbers.split_at(3);
            let mut recorded = recorded.to_vec();
            recorded.sort_unstable();
            let mut records = records(&recorded);
            let most = most_with_a_record(&records.values, found);
            let assigned = records.assign(found);
            assert_eq!(
                assigned.iter().flatten().count(),
                most,
                "{recorded:?} {found:?}"
            );
            case += 1;
        }
    }

    #[test]
    fn many_values_are_assigned_quickly() {
        let values: Vec<u64> = (0..16_000).map(|index| 100 + index % 50).collect();
        let mut sorted = values.clone();
        sorted.sort_unstable();
        let start = std::time::Instant::now();
        let assigned = records(&sorted).assign(&values);
        assert!(assigned.iter().all(Option::is_some));
        assert!(start.elapsed().as_secs() < 20);
    }
}

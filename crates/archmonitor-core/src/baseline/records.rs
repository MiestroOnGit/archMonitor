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
        if lower_is_worse {
            values.reverse();
        }
        Self {
            unmeasured: entry.count.saturating_sub(entry.values.len()),
            values,
            lower_is_worse,
        }
    }

    /// Measure the allowance from the values in `entry`, paired from the worst on.
    /// The value that a finding has already is always allowed.
    pub(super) fn hold_to(&mut self, entry: &BaselineEntry, growth: Growth) {
        let anchors = Self::new(entry, growth).values;
        for (now, anchor) in self.values.iter_mut().rev().zip(anchors.iter().rev()) {
            now.allowed = if self.lower_is_worse {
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
        if self.lower_is_worse {
            u64::MAX - value
        } else {
            value
        }
    }

    /// Use up a record for each of the `found` values that one allows, and return the
    /// recorded ones. As many findings as possible get a record. Among the ways to do
    /// that, unchanged ones keep their own, so that the report names those that changed.
    pub(super) fn assign(&mut self, found: &[u64]) -> Vec<Option<u64>> {
        let mut order: Vec<usize> = (0..found.len()).collect();
        order.sort_by_key(|index| self.badness(found[*index]));
        let mut assigned = vec![None; found.len()];
        let mut most = self.count_fitting(order.iter().map(|index| found[*index]));
        for index in order.clone() {
            let value = found[index];
            let Some(at) = self.values.iter().position(|it| it.value == value) else {
                continue;
            };
            let recorded = self.values.remove(at);
            let others = order.iter().filter(|other| **other != index);
            if self.count_fitting(others.map(|other| found[*other])) + 1 < most {
                self.values.insert(at, recorded);
                continue;
            }
            most -= 1;
            order.retain(|other| *other != index);
            assigned[index] = Some(value);
        }
        for index in order {
            assigned[index] = self.take(found[index]).map(|recorded| recorded.value);
        }
        assigned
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

    /// How many of the values, from the best to the worst, can have a record.
    fn count_fitting(&self, found: impl Iterator<Item = u64>) -> usize {
        let mut left = Self {
            values: self.values.clone(),
            ..Self::default()
        };
        left.lower_is_worse = self.lower_is_worse;
        found.filter(|value| left.take(*value).is_some()).count()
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
}

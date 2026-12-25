//! Findings about copies whose files changed, although the code is what it was.

use super::accepted::AcceptedFindings;
use super::records::Records;
use super::FindingKey;
use crate::report::Finding;
use std::collections::{BTreeMap, BTreeSet};

impl AcceptedFindings<'_> {
    /// Accept findings about copies by the records of the same files, and return the
    /// others.
    pub(super) fn accept_copies(
        &mut self,
        key: &FindingKey,
        indexes: &[usize],
        findings: &[Finding],
        accepted: &mut [bool],
    ) -> Vec<usize> {
        let mut indexes = indexes.to_vec();
        let Some(mut records) = self.remaining.get_mut(key).map(std::mem::take) else {
            return indexes;
        };
        // The record is about the known code, also if other code fits it by its size.
        indexes.sort_by_cached_key(|index| self.known_code.percent_new(&findings[*index]));
        let (known, others): (Vec<usize>, Vec<usize>) = indexes.into_iter().partition(|index| {
            let is_known = self.known_code.accepts(&findings[*index]);
            if is_known {
                self.known_code.take(&findings[*index]);
            }
            is_known
        });
        let mut open = self.accept_by(&mut records, &known, findings, accepted);
        if open.is_empty() {
            // An edit of all copies can change most of the code.
            open = self.accept_by(&mut records, &others, findings, accepted);
            for index in others.iter().filter(|index| accepted[**index]) {
                self.known_code.take(&findings[*index]);
            }
        } else {
            // What is left is the record of known code that grew too far.
            open.extend(others);
        }
        if let Some(left) = self.remaining.get_mut(key) {
            *left = records;
        }
        open
    }

    /// Accept the findings among `open` whose files had the code before. Without one of
    /// the copies, the others can be in other findings than they were. One that is
    /// larger than its own record allows needs such a lost copy, or the records of several
    /// blocks that are one now. Otherwise small steps would add up.
    pub(super) fn accept_known_code(
        &mut self,
        open: &BTreeMap<&FindingKey, Vec<usize>>,
        findings: &mut [Finding],
        accepted: &mut [bool],
    ) {
        let mut grown: BTreeMap<&FindingKey, Vec<usize>> = BTreeMap::new();
        let mut candidates: Vec<usize> = Vec::new();
        for (key, indexes) in open {
            let records = self.remaining.get(key);
            let values = records.map_or(&[][..], |it| &it.values);
            let mut joined: u64 = values.iter().map(|it| it.value).sum();
            let mut indexes = indexes.clone();
            indexes.sort_by_cached_key(|index| {
                let finding = &findings[*index];
                (self.known_code.accepts(finding), finding.value)
            });
            let larger = indexes.split_off(indexes.len().saturating_sub(values.len()));
            let has_lost_copy = self.has_lost_copy_near(key);
            candidates.extend(larger.iter().filter(|index| {
                let left = joined.checked_sub(findings[**index].value.unwrap_or(0));
                joined = left.unwrap_or(joined);
                has_lost_copy || left.is_some()
            }));
            grown.insert(key, larger);
            candidates.extend(indexes);
        }
        // The one with the most known code comes first. Others may want the same code.
        candidates.sort_by_cached_key(|index| self.known_code.percent_new(&findings[*index]));
        let known = candidates.into_iter().filter(|index| {
            let finding = &findings[*index];
            let is_known = self.known_code.accepts(finding);
            if is_known {
                self.known_code.take(finding);
            }
            is_known
        });
        let known: Vec<usize> = known.collect();
        known.iter().for_each(|index| accepted[*index] = true);
        for (key, mut worse) in grown {
            worse.retain(|index| !accepted[*index]);
            let Some(mut records) = self.remaining.get_mut(key).map(std::mem::take) else {
                continue;
            };
            self.name_recorded(&mut records, &worse, findings);
            if let Some(left) = self.remaining.get_mut(key) {
                *left = records;
            }
        }
        for index in known {
            self.drop_records_of(&findings[index]);
        }
        let open = open
            .iter()
            .flat_map(|(key, all)| all.iter().map(|index| (*key, *index)));
        for (key, index) in open {
            accepted[index] =
                accepted[index] || self.take_record_of_more_copies(key, &findings[index]);
        }
    }

    /// Accept a finding by a record of the same files with more copies, if nothing has used
    /// it. An edit can break up one of the copies.
    fn take_record_of_more_copies(&mut self, key: &FindingKey, finding: &Finding) -> bool {
        let Some(value) = finding.value else {
            return false;
        };
        let copies = |key: &FindingKey, file: &String| {
            let places = key.places.iter();
            places.filter(|place| *place == file).count()
        };
        self.remaining.iter_mut().any(|(other, records)| {
            let mut files = other.places.iter().chain(&key.places);
            let has_more = files.all(|file| {
                let left = copies(key, file);
                left > 0 && copies(other, file) >= left
            });
            let mut values = records.values.iter();
            let fitting = values.position(|recorded| recorded.value >= value);
            fitting
                .filter(|_| has_more)
                .map(|at| records.values.remove(at))
                .is_some()
        })
    }

    /// Whether other copies that were recorded in one of these files are not there now.
    fn has_lost_copy_near(&self, key: &FindingKey) -> bool {
        let files: BTreeSet<&String> = key.places.iter().collect();
        let mut others = self.remaining.iter();
        others.any(|(other, records)| {
            *other != key
                && records.left() > 0
                && other.places.iter().any(|place| files.contains(place))
        })
    }

    /// Take out what was recorded for more copies of the code. It does still occur.
    fn drop_records_of(&mut self, finding: &Finding) {
        let places = FindingKey::new(finding).places;
        for (key, records) in &mut self.remaining {
            if places.iter().all(|place| key.places.contains(place)) {
                *records = Records::default();
            }
        }
    }
}

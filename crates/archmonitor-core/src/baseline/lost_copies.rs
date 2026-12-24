//! Duplicate code that lost some of its copies. What is left can be at any part of the
//! places, and can be in several findings.

use super::records::Recorded;
use super::FindingKey;

/// A record for places that no finding has all of any more.
pub(super) struct LostCopies<'a> {
    pub(super) key: &'a FindingKey,
    pub(super) recorded: Recorded,
    /// How much duplicate code it can still accept.
    left: u64,
}

impl<'a> LostCopies<'a> {
    pub(super) fn new(key: &'a FindingKey, recorded: Recorded) -> Self {
        Self {
            key,
            recorded,
            left: recorded.allowed,
        }
    }

    pub(super) fn is_unused(&self) -> bool {
        self.left == self.recorded.allowed
    }

    pub(super) fn allows(&self, places: &[String], value: u64) -> bool {
        let mut own = self.key.places.iter();
        // Both are sorted, and a file is in there once for each copy.
        value <= self.left && places.iter().all(|it| own.any(|place| place == it))
    }

    pub(super) fn take(&mut self, value: u64) {
        self.left -= value;
    }
}

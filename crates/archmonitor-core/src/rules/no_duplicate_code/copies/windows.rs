//! Which windows appear at more than one place.

use super::rolling_hash::RollingHash;
use super::variety::Variety;
use std::ops::Range;

/// Where a window or a block starts: the index of the sequence, and that of the token
/// in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    pub(super) sequence: usize,
    pub(super) start: usize,
}

/// One way to compare the sequences.
pub(in super::super) struct Pass {
    /// An empty one takes no part.
    pub(in super::super) sequences: Vec<Vec<u64>>,
    /// Which sequences ask for blocks of `min` tokens. Each block is in one of them.
    pub(in super::super) asks: Vec<bool>,
    /// For which sequences the blocks that they ask for are errors.
    pub(in super::super) errors: Vec<bool>,
    pub(in super::super) min: usize,
    /// Whether a window is a part of a table, such as a list of numbers, and not code.
    pub(in super::super) is_table: fn(&Variety) -> bool,
}

/// A window that appears at more than one place.
pub(super) struct Kind {
    /// Its places among all of them. There they are in order.
    pub(super) places: Range<usize>,
    pub(super) length: usize,
    pub(super) is_error: bool,
}

#[derive(Default)]
pub(super) struct Windows {
    pub(super) places: Vec<Place>,
    pub(super) kinds: Vec<Kind>,
}

impl Windows {
    pub(super) fn add(&mut self, pass: &Pass) {
        let mut hashes: Vec<(u64, Place)> = Vec::new();
        for (sequence, tokens) in pass.sequences.iter().enumerate() {
            let windows = RollingHash::new(tokens, pass.min);
            hashes.extend(windows.map(|(start, hash)| (hash, Place { sequence, start })));
        }
        hashes.sort_unstable();
        let mut repeated: Vec<Vec<Place>> = Vec::new();
        for same in hashes.chunk_by(|left, right| left.0 == right.0) {
            if same.len() > 1 {
                repeated.extend(pass.copies_among(same));
            }
        }
        drop(hashes);
        // Next to each other, windows differ by one token.
        repeated.sort_unstable_by_key(|places| places[0]);
        let mut variety = Variety::new(pass.min);
        for places in repeated {
            let first = places[0];
            let sequence = &pass.sequences[first.sequence];
            variety.move_to(first.sequence, sequence, first.start);
            if (pass.is_table)(&variety) {
                continue;
            }
            let start = self.places.len();
            let asks = |place: &Place| pass.asks[place.sequence];
            let is_error = |place: &Place| asks(place) && pass.errors[place.sequence];
            let is_error = places.iter().any(is_error);
            self.places.extend(places);
            self.kinds.push(Kind {
                places: start..self.places.len(),
                length: pass.min,
                is_error,
            });
        }
    }

    pub(super) fn places_of(&self, kind: usize) -> &[Place] {
        &self.places[self.kinds[kind].places.clone()]
    }
}

impl Pass {
    fn window(&self, place: Place) -> &[u64] {
        &self.sequences[place.sequence][place.start..place.start + self.min]
    }

    /// The places among those with the same hash that hold copies of the first one.
    fn copies_among(&self, same: &[(u64, Place)]) -> Option<Vec<Place>> {
        let block = self.window(same[0].1);
        let places = same.iter().map(|(_, place)| *place);
        let mut places: Vec<Place> = places.filter(|it| self.window(*it) == block).collect();
        let (first, last) = (places[0], places[places.len() - 1]);
        if first.sequence == last.sequence {
            // A window does not count as a copy of one that it overlaps.
            places.retain(|place| {
                place.start - first.start >= self.min || last.start - place.start >= self.min
            });
        }
        let is_asked_for = places.iter().any(|place| self.asks[place.sequence]);
        (places.len() > 1 && is_asked_for).then_some(places)
    }
}

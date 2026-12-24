//! Find the blocks that several sequences of numbers share.

use std::collections::HashMap;

/// Blocks with fewer different tokens than one in this many are tables, such as a
/// list of numbers, and not code.
const REPETITION: usize = 10;

/// A base for the rolling hash. Any large odd number works, because equal hashes are
/// compared token by token.
const BASE: u64 = 0x9E37_79B9_7F4A_7C15;

/// Where a block starts: the index of the sequence, and that of the token in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    pub(super) sequence: usize,
    pub(super) start: usize,
}

/// A block that appears at several places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Copies {
    /// In order, each with the end of the block there.
    pub(super) places: Vec<(Place, usize)>,
    /// How many tokens all places share.
    pub(super) shared: usize,
}

/// The blocks of at least `min` tokens that appear more than once. No token is part
/// of two blocks. Blocks that follow each other at all of their places, with a small
/// change between them, count as one.
pub(super) fn find_copies(sequences: &[Vec<u64>], min: usize) -> Vec<Copies> {
    let windows = repeated_windows(sequences, min);
    let mut taken: Vec<Vec<bool>> = sequences.iter().map(|it| vec![false; it.len()]).collect();
    let mut found: Vec<Copies> = Vec::new();
    for (sequence, tokens) in sequences.iter().enumerate() {
        let mut free_from = 0;
        for (start, hash) in RollingHash::new(tokens, min) {
            let Some(places) = windows.get(&hash).filter(|_| start >= free_from) else {
                continue;
            };
            let first = Place { sequence, start };
            let Some(copies) = copies_from(sequences, first, places, min, &taken) else {
                continue;
            };
            for (place, end) in &copies.places {
                taken[place.sequence][place.start..*end].fill(true);
            }
            free_from = copies.places[0].1;
            add(&mut found, copies, min);
        }
    }
    found
}

/// The places of each window of `min` tokens that appears more than once.
fn repeated_windows(sequences: &[Vec<u64>], min: usize) -> HashMap<u64, Vec<Place>> {
    let mut windows: HashMap<u64, Vec<Place>> = HashMap::new();
    for (sequence, tokens) in sequences.iter().enumerate() {
        for (start, hash) in RollingHash::new(tokens, min) {
            let place = Place { sequence, start };
            windows.entry(hash).or_default().push(place);
        }
    }
    windows.retain(|_, places| places.len() > 1);
    windows
}

/// The longest block that starts at `first` and at some of `places`.
fn copies_from(
    sequences: &[Vec<u64>],
    first: Place,
    places: &[Place],
    min: usize,
    taken: &[Vec<bool>],
) -> Option<Copies> {
    let tokens = |place: Place| &sequences[place.sequence][place.start..];
    let block = &tokens(first)[..min];
    let is_free = |place: &Place| {
        let range = place.start..place.start + min;
        !taken[place.sequence][range].contains(&true)
    };
    if !is_free(&first) || is_table(block) {
        return None;
    }
    let mut chosen = vec![first];
    for place in places.iter().copied().filter(|place| *place > first) {
        let last = chosen[chosen.len() - 1];
        let overlaps = last.sequence == place.sequence && place.start < last.start + min;
        if !overlaps && is_free(&place) && tokens(place)[..min] == *block {
            chosen.push(place);
        }
    }
    if chosen.len() < 2 {
        return None;
    }
    let can_grow = |length: usize| {
        let next = tokens(first).get(length);
        next.is_some()
            && chosen.iter().enumerate().all(|(index, place)| {
                let end = place.start + length;
                let following = chosen.get(index + 1);
                let is_apart = following.is_none_or(|following| {
                    following.sequence != place.sequence || end < following.start
                });
                is_apart && tokens(*place).get(length) == next && !taken[place.sequence][end]
            })
    };
    let mut length = min;
    while can_grow(length) {
        length += 1;
    }
    Some(Copies {
        places: chosen
            .into_iter()
            .map(|place| (place, place.start + length))
            .collect(),
        shared: length,
    })
}

fn is_table(block: &[u64]) -> bool {
    let mut different = block.to_vec();
    different.sort_unstable();
    different.dedup();
    different.len() * REPETITION < block.len()
}

/// Add a block, or extend the one before it when a small change parts them.
fn add(found: &mut Vec<Copies>, copies: Copies, max_gap: usize) {
    let continues = |before: &&mut Copies| {
        let mut pairs = before.places.iter().zip(&copies.places);
        before.places.len() == copies.places.len()
            && pairs.all(|((old, end), (new, _))| {
                old.sequence == new.sequence && new.start >= *end && new.start - end <= max_gap
            })
    };
    match found.iter_mut().rev().find(continues) {
        Some(before) => {
            before.shared += copies.shared;
            for ((_, end), (_, new_end)) in before.places.iter_mut().zip(copies.places) {
                *end = new_end;
            }
        }
        None => found.push(copies),
    }
}

/// The hash of each window of `length` tokens, with its start.
struct RollingHash<'a> {
    tokens: &'a [u64],
    length: usize,
    start: usize,
    hash: u64,
    /// The weight of the token that leaves the window.
    weight: u64,
}

impl<'a> RollingHash<'a> {
    fn new(tokens: &'a [u64], length: usize) -> Self {
        let first = tokens.get(..length).unwrap_or_default().iter();
        Self {
            tokens,
            length,
            start: 0,
            hash: first.fold(0, |hash: u64, token| {
                hash.wrapping_mul(BASE).wrapping_add(*token)
            }),
            weight: (1..length).fold(1, |weight: u64, _| weight.wrapping_mul(BASE)),
        }
    }
}

impl Iterator for RollingHash<'_> {
    type Item = (usize, u64);

    fn next(&mut self) -> Option<Self::Item> {
        let end = self.start + self.length;
        if end > self.tokens.len() {
            return None;
        }
        let current = (self.start, self.hash);
        if let Some(next) = self.tokens.get(end) {
            let leaving = self.tokens[self.start].wrapping_mul(self.weight);
            self.hash = self.hash.wrapping_sub(leaving);
            self.hash = self.hash.wrapping_mul(BASE).wrapping_add(*next);
        }
        self.start += 1;
        Some(current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Different numbers for each seed.
    fn code(seed: u64, length: u64) -> Vec<u64> {
        (0..length).map(|index| seed * 1000 + index).collect()
    }

    /// Each block as (sequence, start, end) for its places, and its shared length.
    type Found = (Vec<(usize, usize, usize)>, usize);

    fn found(sequences: &[Vec<u64>]) -> Vec<Found> {
        let copies = find_copies(sequences, 10);
        let places = |copies: &Copies| {
            let places = copies.places.iter();
            places
                .map(|(place, end)| (place.sequence, place.start, *end))
                .collect()
        };
        copies.iter().map(|it| (places(it), it.shared)).collect()
    }

    #[test]
    fn a_block_grows_as_far_as_all_places_agree() {
        let left = [code(1, 5), code(2, 14), code(3, 5)].concat();
        let right = [code(4, 2), code(2, 14), code(5, 5)].concat();
        let expected = (vec![(0, 5, 19), (1, 2, 16)], 14);
        assert_eq!(found(&[left, right]), [expected]);
        assert!(found(&[code(1, 9), code(1, 9)]).is_empty());
        assert!(found(&[code(1, 3), Vec::new()]).is_empty());
    }

    #[test]
    fn copies_in_one_sequence_do_not_overlap() {
        let twice = [code(1, 12), code(1, 12)].concat();
        assert_eq!(found(&[twice]), [(vec![(0, 0, 12), (0, 12, 24)], 12)]);
    }

    #[test]
    fn a_small_change_in_the_middle_leaves_one_block() {
        let old = [code(1, 12), code(2, 2), code(3, 12)].concat();
        let new = [code(1, 12), code(4, 4), code(3, 12)].concat();
        let expected = (vec![(0, 0, 26), (1, 0, 28)], 24);
        assert_eq!(found(&[old.clone(), new]), [expected]);
        let far = [code(1, 12), code(4, 11), code(3, 12)].concat();
        assert_eq!(found(&[old, far]).len(), 2);
    }

    #[test]
    fn tables_are_no_code() {
        assert!(find_copies(&[vec![7; 90], vec![7; 90]], 30).is_empty());
    }
}

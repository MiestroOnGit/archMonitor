//! Find the blocks that several sequences of numbers share.

mod rolling_hash;

use rolling_hash::RollingHash;
use std::collections::HashMap;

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

/// One way to compare the sequences.
pub(super) struct Pass<'a> {
    /// An empty one takes no part.
    pub(super) sequences: Vec<&'a [u64]>,
    /// Which sequences ask for blocks of `min` tokens. Each block is in one of them.
    pub(super) asks: Vec<bool>,
    pub(super) min: usize,
    /// Whether so few different tokens are a table, such as a list of numbers, and
    /// not code.
    pub(super) is_table: fn(&[u64]) -> bool,
}

/// The blocks that some passes found. Each pass adds those that are not part of an
/// earlier one.
pub(super) struct Search {
    blocks: Vec<Copies>,
    /// For each sequence, the blocks in it, as the index of the block and of its
    /// place.
    covers: Vec<Vec<(usize, usize)>>,
    found: Vec<Copies>,
}

impl Search {
    pub(super) fn new(sequences: usize) -> Self {
        Self {
            blocks: Vec::new(),
            covers: vec![Vec::new(); sequences],
            found: Vec::new(),
        }
    }

    /// Add the blocks of at least `min` tokens that appear more than once. Where only
    /// some of its places share more, the rest is a block of its own.
    pub(super) fn run(&mut self, pass: &Pass) {
        let first_new = self.found.len();
        for places in repeated_windows(pass) {
            let places = apart(&places, pass.min);
            if places.len() < 2 || self.covers(&places, pass.min) {
                continue;
            }
            if let Some(copies) = pass.copies_from(&places) {
                self.cover(&copies);
                add(&mut self.found, first_new, copies, pass.min);
            }
        }
    }

    /// All blocks, by their first place.
    pub(super) fn finish(self) -> Vec<Copies> {
        let mut containing: HashMap<usize, Vec<usize>> = HashMap::new();
        for (index, copies) in self.found.iter().enumerate() {
            let mut sequences: Vec<_> = copies.places.iter().map(|it| it.0.sequence).collect();
            sequences.dedup();
            for sequence in sequences {
                containing.entry(sequence).or_default().push(index);
            }
        }
        // A block that was joined from two can hold one that was found between them.
        let is_part = |index: usize, copies: &Copies| {
            let others = &containing[&copies.places[0].0.sequence];
            others.iter().any(|other| {
                let whole = &self.found[*other];
                let is_larger = (whole.shared, index) > (copies.shared, *other);
                is_larger && holds(whole, copies)
            })
        };
        let all = self.found.iter().enumerate();
        let mut found: Vec<Copies> = all
            .filter(|(index, copies)| !is_part(*index, copies))
            .map(|(_, copies)| copies.clone())
            .collect();
        found.sort_by_key(|copies| copies.places[0]);
        found
    }

    /// Whether blocks of `min` tokens at `places` overlap with one block at all of
    /// them. What goes on after that block is looked at later.
    fn covers(&self, places: &[Place], min: usize) -> bool {
        let first = places[0];
        self.covers[first.sequence].iter().any(|(block, place)| {
            let block = &self.blocks[*block].places[*place..];
            let overlap = |(other, end): &(Place, usize), place: &Place| {
                other.sequence == place.sequence
                    && other.start < place.start + min
                    && place.start < *end
            };
            // Both are in order.
            let mut others = block.iter();
            overlap(&block[0], &first)
                && places
                    .iter()
                    .all(|place| others.any(|it| overlap(it, place)))
        })
    }

    fn cover(&mut self, copies: &Copies) {
        for (index, (place, _)) in copies.places.iter().enumerate() {
            self.covers[place.sequence].push((self.blocks.len(), index));
        }
        self.blocks.push(copies.clone());
    }
}

impl Pass<'_> {
    fn tokens(&self, place: Place) -> &[u64] {
        &self.sequences[place.sequence][place.start..]
    }

    /// The longest block that starts at all of `places`, whose windows have the same
    /// hash.
    fn copies_from(&self, places: &[Place]) -> Option<Copies> {
        let block = &self.tokens(places[0])[..self.min];
        let mut places = places.to_vec();
        places.retain(|place| self.tokens(*place)[..self.min] == *block);
        let is_asked_for = places.iter().any(|place| self.asks[place.sequence]);
        if places.len() < 2 || !is_asked_for || (self.is_table)(block) {
            return None;
        }
        let can_grow = |length: usize| {
            let next = self.tokens(places[0]).get(length);
            let follows = |place: &Place| self.tokens(*place).get(length) == next;
            let is_apart = |pair: &[Place]| {
                pair[0].sequence != pair[1].sequence || pair[0].start + length < pair[1].start
            };
            next.is_some() && places.iter().all(follows) && places.windows(2).all(is_apart)
        };
        let mut length = self.min;
        while can_grow(length) {
            length += 1;
        }
        let with_end = |place: Place| (place, place.start + length);
        Some(Copies {
            places: places.into_iter().map(with_end).collect(),
            shared: length,
        })
    }
}

/// The places of each window of `min` tokens that appears more than once. Both the
/// windows and their places are in order.
fn repeated_windows(pass: &Pass) -> Vec<Vec<Place>> {
    let mut windows: HashMap<u64, Vec<Place>> = HashMap::new();
    for (sequence, tokens) in pass.sequences.iter().enumerate() {
        for (start, hash) in RollingHash::new(tokens, pass.min) {
            let place = Place { sequence, start };
            windows.entry(hash).or_default().push(place);
        }
    }
    let repeated = windows.into_values().filter(|places| places.len() > 1);
    let mut repeated: Vec<_> = repeated.collect();
    repeated.sort_unstable_by_key(|places| places[0]);
    repeated
}

/// Leave out the places whose windows overlap an earlier one.
fn apart(places: &[Place], min: usize) -> Vec<Place> {
    let mut chosen: Vec<Place> = Vec::new();
    for place in places {
        let overlaps =
            |last: &Place| last.sequence == place.sequence && place.start < last.start + min;
        if !chosen.last().is_some_and(overlaps) {
            chosen.push(*place);
        }
    }
    chosen
}

/// Whether each place of `part` lies in another place of `whole`.
fn holds(whole: &Copies, part: &Copies) -> bool {
    let mut around = whole.places.iter();
    part.places.iter().all(|(place, end)| {
        around.any(|(outer, outer_end)| {
            outer.sequence == place.sequence && outer.start <= place.start && end <= outer_end
        })
    })
}

/// Add a block, or extend one from `first_new` on when a small change parts them.
fn add(found: &mut Vec<Copies>, first_new: usize, copies: Copies, max_gap: usize) {
    let continues = |before: &&mut Copies| {
        let mut pairs = before.places.iter().zip(&copies.places);
        before.places.len() == copies.places.len()
            && pairs.all(|((old, end), (new, _))| {
                old.sequence == new.sequence && new.start >= *end && new.start - end <= max_gap
            })
    };
    match found[first_new..].iter_mut().rev().find(continues) {
        Some(before) => {
            before.shared += copies.shared;
            for ((_, end), (_, new_end)) in before.places.iter_mut().zip(copies.places) {
                *end = new_end;
            }
        }
        None => found.push(copies),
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
        let mut search = Search::new(sequences.len());
        search.run(&Pass {
            sequences: sequences.iter().map(Vec::as_slice).collect(),
            asks: vec![true; sequences.len()],
            min: 10,
            is_table: |block| block.iter().all(|token| *token == block[0]),
        });
        let copies = search.finish();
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
        assert!(found(&[vec![7; 90], vec![7; 90]]).is_empty());
    }

    #[test]
    fn a_part_that_is_at_another_place_too_is_a_block_of_its_own() {
        let whole = [code(1, 20), code(2, 20), code(3, 20)].concat();
        let part = [code(4, 5), code(2, 20)].concat();
        let two = (vec![(0, 0, 60), (1, 0, 60)], 60);
        let three = (vec![(0, 20, 40), (1, 20, 40), (2, 5, 25)], 20);
        let sequences = [whole.clone(), whole.clone(), part.clone()];
        assert_eq!(found(&sequences), [two, three]);
        // The part comes first, and the others go on after it.
        let three = (vec![(0, 5, 25), (1, 20, 40), (2, 20, 40)], 20);
        let before = (vec![(1, 0, 60), (2, 0, 60)], 60);
        assert_eq!(found(&[part, whole.clone(), whole]), [three, before]);
    }

    #[test]
    fn a_change_in_one_of_three_copies_leaves_one_block() {
        let old = [code(1, 12), code(2, 2), code(3, 12)].concat();
        let new = [code(1, 12), code(4, 2), code(3, 12)].concat();
        let expected = (vec![(0, 0, 26), (1, 0, 26), (2, 0, 26)], 24);
        assert_eq!(found(&[old.clone(), old, new]), [expected]);
    }

    #[test]
    fn a_block_repeated_many_times_is_one() {
        let ten = code(1, 7).repeat(10);
        let copies = found(&[ten]);
        assert_eq!(copies.len(), 1);
        assert_eq!(copies[0].0.len(), 5);
    }

    #[test]
    fn a_length_that_nothing_has_finds_nothing() {
        assert_eq!(RollingHash::new(&code(1, 20), usize::MAX).count(), 0);
    }
}

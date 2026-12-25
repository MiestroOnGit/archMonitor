//! Put the windows together to blocks.

use super::windows::{Place, Windows};
use std::collections::BTreeSet;
use std::iter;
use std::ops::Range;

/// A part of a sequence that has copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Block {
    pub(in super::super) sequence: usize,
    pub(in super::super) start: usize,
    pub(in super::super) end: usize,
    /// The parts of it that have copies. Small changes in the middle do not count.
    pub(in super::super) parts: Vec<Range<usize>>,
}

pub(super) struct Blocks {
    /// In order.
    pub(super) all: Vec<Block>,
    /// For each place of the windows, the block around it.
    around: Vec<usize>,
    /// For each block, the kinds of its windows.
    kinds: Vec<Vec<usize>>,
}

impl Blocks {
    pub(super) fn new(windows: &Windows) -> Self {
        let mut entries: Vec<Entry> = Vec::with_capacity(windows.places.len());
        for (kind, item) in windows.kinds.iter().enumerate() {
            let places = item.places.clone();
            entries.extend(places.map(|index| Entry {
                place: windows.places[index],
                length: item.length,
                kind,
                index,
            }));
        }
        entries.sort_unstable();
        let mut all: Vec<Block> = Vec::new();
        let mut kinds: Vec<Vec<usize>> = Vec::new();
        let mut around = vec![0; entries.len()];
        // The entries at the last place.
        let mut last: Vec<&Entry> = Vec::new();
        for entry in &entries {
            let before = all.last_mut();
            match before.filter(|block| continues(windows, block, &last, entry)) {
                Some(block) => block.extend(entry),
                None => {
                    // Copies in a row do not overlap.
                    let before = all.last_mut();
                    let before = before.filter(|it| repeats(windows, it, entry));
                    before.into_iter().for_each(|it| it.end_before(entry.place));
                    all.push(Block::new(entry));
                    kinds.push(Vec::new());
                }
            }
            around[entry.index] = all.len() - 1;
            kinds
                .last_mut()
                .into_iter()
                .for_each(|it| it.push(entry.kind));
            if last.first().is_some_and(|it| it.place != entry.place) {
                last.clear();
            }
            last.push(entry);
        }
        Self { all, around, kinds }
    }

    pub(super) fn kinds_in(&self, block: usize) -> &[usize] {
        &self.kinds[block]
    }

    /// The blocks that have a window in common with this one, which is among them.
    pub(super) fn sharing_with(&self, windows: &Windows, block: usize) -> BTreeSet<usize> {
        let kinds = self.kinds[block].iter();
        let places = kinds.flat_map(|kind| windows.kinds[*kind].places.clone());
        places.map(|place| self.around[place]).collect()
    }
}

impl Block {
    fn new(entry: &Entry) -> Self {
        let (start, end) = (entry.place.start, entry.place.start + entry.length);
        Self {
            sequence: entry.place.sequence,
            start,
            end,
            parts: iter::once(start..end).collect(),
        }
    }

    fn extend(&mut self, entry: &Entry) {
        let end = entry.place.start + entry.length;
        if end <= self.end {
            return;
        }
        match self
            .parts
            .last_mut()
            .filter(|part| entry.place.start <= part.end)
        {
            Some(part) => part.end = end,
            None => self.parts.push(entry.place.start..end),
        }
        self.end = end;
    }

    /// Leave the tokens from `place` on to the next block.
    fn end_before(&mut self, place: Place) {
        if self.sequence == place.sequence && place.start < self.end {
            self.end = place.start;
            self.parts.retain(|part| part.start < place.start);
            let last = self.parts.last_mut().into_iter();
            last.for_each(|part| part.end = part.end.min(place.start));
        }
    }

    /// How many of its tokens have copies.
    pub(in super::super) fn tokens(&self) -> usize {
        self.parts.iter().map(Range::len).sum()
    }
}

/// A window at one of its places.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
    place: Place,
    length: usize,
    kind: usize,
    /// The place among all of them.
    index: usize,
}

/// Whether a block goes on with the window at `entry`, which comes after those of
/// `last`.
fn continues(windows: &Windows, block: &Block, last: &[&Entry], entry: &Entry) -> bool {
    let place = entry.place;
    if block.sequence != place.sequence || place.start > block.end + entry.length {
        return false;
    }
    let goes_on =
        place.start < block.end || last.iter().any(|it| has_same_step(windows, it, entry));
    goes_on && !repeats(windows, block, entry)
}

/// Whether the block has the window already. Then this is the start of a copy of it.
fn repeats(windows: &Windows, block: &Block, entry: &Entry) -> bool {
    let places = windows.places_of(entry.kind);
    let start = Place {
        start: block.start,
        ..entry.place
    };
    let before = places.get(places.partition_point(|place| *place < start));
    before.is_some_and(|before| {
        before.sequence == start.sequence && before.start + entry.length <= entry.place.start
    })
}

/// Whether the two windows follow each other at another place too, with no more than a
/// small change between them.
fn has_same_step(windows: &Windows, from: &Entry, to: &Entry) -> bool {
    let starts = windows.places_of(from.kind);
    let ends = windows.places_of(to.kind);
    let reach = from.length + to.length;
    let goes_on_to = |start: &Place, end: &Place| {
        let is_near = start <= end && end.start <= start.start.saturating_add(reach);
        start.sequence == end.sequence && is_near && *start != from.place && *end != to.place
    };
    // One of the two can be all over the project.
    if ends.len() <= starts.len() {
        ends.iter().any(|end| {
            let first = Place {
                start: end.start.saturating_sub(reach),
                ..*end
            };
            let near = &starts[starts.partition_point(|place| *place < first)..];
            let mut near = near.iter().take_while(|start| *start <= end);
            near.any(|start| goes_on_to(start, end))
        })
    } else {
        starts.iter().any(|start| {
            let last = Place {
                start: start.start.saturating_add(reach),
                ..*start
            };
            let near = &ends[ends.partition_point(|place| place < start)..];
            let mut near = near.iter().take_while(|end| **end <= last);
            near.any(|end| goes_on_to(start, end))
        })
    }
}

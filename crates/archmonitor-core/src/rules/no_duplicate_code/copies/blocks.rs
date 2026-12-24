//! Put the windows together to blocks.

use super::windows::{Kind, Place, Windows};

/// A part of a sequence that has copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in super::super) struct Block {
    pub(in super::super) sequence: usize,
    pub(in super::super) start: usize,
    pub(in super::super) end: usize,
    /// How many of its tokens have copies. Small changes in the middle do not count.
    pub(in super::super) tokens: usize,
}

pub(super) struct Blocks {
    /// In order.
    pub(super) all: Vec<Block>,
    /// For each place of the windows, the block around it.
    around: Vec<usize>,
    /// For each block, another one of its group. The last one names itself.
    next: Vec<usize>,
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
                    all.push(Block {
                        sequence: entry.place.sequence,
                        start: entry.place.start,
                        end: entry.place.start + entry.length,
                        tokens: entry.length,
                    });
                }
            }
            around[entry.index] = all.len() - 1;
            if last.first().is_some_and(|it| it.place != entry.place) {
                last.clear();
            }
            last.push(entry);
        }
        let next = (0..all.len()).collect();
        let mut blocks = Self { all, around, next };
        for kind in &windows.kinds {
            blocks.join(kind);
        }
        blocks
    }

    pub(super) fn of_kind(&self, kind: &Kind) -> &[usize] {
        &self.around[kind.places.clone()]
    }

    /// Put all blocks that have a window in one group.
    fn join(&mut self, kind: &Kind) {
        let first = self.around[kind.places.start];
        for place in kind.places.clone() {
            let (left, right) = (self.root(first), self.root(self.around[place]));
            self.next[left.max(right)] = left.min(right);
        }
    }

    fn root(&mut self, mut block: usize) -> usize {
        while self.next[block] != block {
            self.next[block] = self.next[self.next[block]];
            block = self.next[block];
        }
        block
    }

    /// The blocks that are copies of each other, in order.
    pub(super) fn groups(&self) -> Vec<Vec<usize>> {
        let mut groups: Vec<Vec<usize>> = vec![Vec::new(); self.all.len()];
        for block in 0..self.all.len() {
            let mut root = block;
            while self.next[root] != root {
                root = self.next[root];
            }
            groups[root].push(block);
        }
        groups.retain(|group| group.len() > 1);
        groups
    }
}

impl Block {
    fn extend(&mut self, entry: &Entry) {
        let end = entry.place.start + entry.length;
        if end > self.end {
            self.tokens += end - self.end.max(entry.place.start);
            self.end = end;
        }
    }

    /// Leave the tokens from `place` on to the next block.
    fn end_before(&mut self, place: Place) {
        if self.sequence == place.sequence && place.start < self.end {
            self.tokens -= self.end - place.start;
            self.end = place.start;
        }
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
    let is_next = last.iter().any(|it| place.start <= it.place.start + 1);
    let goes_on = is_next || last.iter().any(|it| has_same_step(windows, it, entry));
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
    let mut ends = windows.places_of(to.kind).iter();
    ends.any(|end| {
        let reach = from.length + to.length;
        let first = Place {
            start: end.start.saturating_sub(reach),
            ..*end
        };
        let near = starts[starts.partition_point(|place| *place < first)..].iter();
        let mut near = near.take_while(|place| *place <= end);
        *end != to.place && near.any(|place| *place != from.place)
    })
}

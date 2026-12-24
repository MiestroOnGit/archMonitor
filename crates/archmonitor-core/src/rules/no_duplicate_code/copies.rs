//! Find the blocks that several sequences of numbers share.
//!
//! Every window of a fixed length that appears at two places marks its tokens there.
//! Marked tokens next to each other are a block, and blocks that have a window in common
//! are copies of each other. Neither step depends on the order of the sequences, and
//! without one of them, the others share no more than before.

mod blocks;
mod rolling_hash;
mod variety;
mod windows;

pub(super) use blocks::Block;
pub(super) use variety::Variety;
pub(super) use windows::Pass;

use blocks::Blocks;
use std::cmp::Reverse;
use windows::Windows;

/// Blocks that share code, each with at least one of the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Copies {
    /// The block with the most tokens, or the first of several.
    pub(super) largest: Block,
    /// The others in order, each with whether it shares code with the largest itself.
    pub(super) others: Vec<(Block, bool)>,
    /// Whether they are an error for a sequence that asked for them.
    pub(super) is_error: bool,
}

impl Copies {
    /// How many tokens there are more than without the copies.
    pub(super) fn surplus(&self) -> usize {
        self.others.iter().map(|(block, _)| block.tokens).sum()
    }
}

/// What any of the passes finds.
pub(super) fn find(passes: &[Pass]) -> Vec<Copies> {
    let mut windows = Windows::default();
    for pass in passes {
        windows.add(pass);
    }
    let blocks = Blocks::new(&windows);
    let groups = blocks.groups();
    let mut largest: Vec<Option<usize>> = vec![None; blocks.all.len()];
    for group in &groups {
        let first = group
            .iter()
            .copied()
            .min_by_key(|index| (Reverse(blocks.all[*index].tokens), *index));
        for index in group {
            largest[*index] = first;
        }
    }
    let marks = Marks::new(&windows, &blocks, &largest);
    let copies = groups.iter().filter_map(|group| {
        let first = largest[group[0]]?;
        let others = group.iter().filter(|index| **index != first);
        let others = others.map(|index| (blocks.all[*index].clone(), marks.is_direct[*index]));
        Some(Copies {
            largest: blocks.all[first].clone(),
            others: others.collect(),
            is_error: marks.is_error[first],
        })
    });
    let mut copies: Vec<Copies> = copies.collect();
    copies.sort_by_key(|copies| (copies.largest.sequence, copies.largest.start));
    copies
}

/// What the windows say about each block.
struct Marks {
    /// Whether it has a window in common with the largest of its group.
    is_direct: Vec<bool>,
    /// For the largest of a group, whether the group is an error.
    is_error: Vec<bool>,
}

impl Marks {
    fn new(windows: &Windows, blocks: &Blocks, largest: &[Option<usize>]) -> Self {
        let mut marks = Self {
            is_direct: vec![false; largest.len()],
            is_error: vec![false; largest.len()],
        };
        for (index, kind) in windows.kinds.iter().enumerate() {
            let places = blocks.of_kind(kind);
            let Some(first) = places.first().and_then(|block| largest[*block]) else {
                continue;
            };
            marks.is_error[first] |= windows.kinds[index].is_error;
            if places.contains(&first) {
                places
                    .iter()
                    .for_each(|block| marks.is_direct[*block] = true);
            }
        }
        marks
    }
}

#[cfg(test)]
mod tests;

//! Find the blocks that several sequences of numbers share.
//!
//! Every window of a fixed length that appears at two places marks its tokens there.
//! Marked tokens next to each other are a block, and blocks that have a window in common
//! are copies of each other. The largest block and its copies are reported first, then
//! the largest of the rest. No step depends on the order of the sequences, and without
//! one of them, the others mark no more than before.

mod blocks;
mod rolling_hash;
mod variety;
mod windows;

pub(super) use blocks::Block;
pub(super) use variety::Variety;
pub(super) use windows::Pass;

use blocks::Blocks;
use std::collections::BTreeSet;
use windows::Windows;

/// A block, and the others that share code with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Copies {
    /// The block with the most tokens among those that no other finding has.
    pub(super) largest: Block,
    /// In order.
    pub(super) others: Vec<Block>,
    /// Whether they are an error for a sequence that asked for them.
    pub(super) is_error: bool,
}

impl Copies {
    pub(super) fn all(&self) -> impl Iterator<Item = &Block> {
        self.others.iter().chain([&self.largest])
    }

    /// How many tokens there are more than without the copies. One that is larger, and in
    /// another finding too, has no more of this block than all of it.
    pub(super) fn surplus(&self) -> usize {
        let most = self.largest.tokens();
        let others = self.others.iter();
        others.map(|block| block.tokens().min(most)).sum()
    }
}

/// What any of the passes finds.
pub(super) fn find(passes: &[Pass]) -> Vec<Copies> {
    let mut windows = Windows::default();
    for pass in passes {
        windows.add(pass);
    }
    let blocks = Blocks::new(&windows);
    let mut is_reported = vec![false; blocks.all.len()];
    let mut copies = Vec::new();
    for first in largest_first(passes, &blocks) {
        if is_reported[first] {
            continue;
        }
        let same = blocks.sharing_with(&windows, first);
        let new = same.iter().filter(|block| !is_reported[**block]);
        let mut kinds = new.flat_map(|block| blocks.kinds_in(*block));
        let is_error = kinds.any(|kind| windows.kinds[*kind].is_error);
        same.iter().for_each(|block| is_reported[*block] = true);
        let largest = named(&windows, &blocks, first, &same);
        let others = same.iter().filter(|block| **block != largest);
        copies.push(Copies {
            largest: blocks.all[largest].clone(),
            others: others.map(|block| blocks.all[*block].clone()).collect(),
            is_error,
        });
    }
    copies.retain(|copies| !copies.others.is_empty());
    copies.sort_by_key(|copies| (copies.largest.sequence, copies.largest.start));
    copies
}

/// The blocks by their size. Those of the same size are in the order of their tokens, so
/// that the order of the sequences does not matter.
fn largest_first(passes: &[Pass], blocks: &Blocks) -> Vec<usize> {
    let tokens = |index: usize| {
        let block = &blocks.all[index];
        let sequence = passes.iter().map(|pass| &pass.sequences[block.sequence]);
        let sequence = sequence.max_by_key(|sequence| sequence.len());
        sequence.map(|sequence| &sequence[block.start..block.end])
    };
    let sizes: Vec<usize> = blocks.all.iter().map(Block::tokens).collect();
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|left, right| {
        let by_size = sizes[*right].cmp(&sizes[*left]);
        by_size.then_with(|| tokens(*left).cmp(&tokens(*right)))
    });
    order
}

/// The block that a finding names: the first one of those that are as large as `largest`
/// and share code with the same others.
fn named(windows: &Windows, blocks: &Blocks, largest: usize, same: &BTreeSet<usize>) -> usize {
    let tokens = blocks.all[largest].tokens();
    let mut as_large = same.iter().copied();
    let first = as_large.find(|block| blocks.all[*block].tokens() == tokens);
    let first = first.filter(|first| blocks.sharing_with(windows, *first) == *same);
    first.unwrap_or(largest)
}

#[cfg(test)]
mod tests;

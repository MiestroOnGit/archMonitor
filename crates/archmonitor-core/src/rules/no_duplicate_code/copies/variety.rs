//! How many different tokens a window has.

use std::collections::HashMap;
use std::hash::Hash;

/// How many tokens next to each other show the shape of the code there.
const PIECE: usize = 4;

/// Counts the tokens of one window after the other.
pub(in super::super) struct Variety {
    length: usize,
    /// The index of the sequence, and the start in it.
    place: Option<(usize, usize)>,
    tokens: HashMap<u64, usize>,
    pieces: HashMap<[u64; PIECE], usize>,
}

impl Variety {
    pub(super) fn new(length: usize) -> Self {
        Self {
            length,
            place: None,
            tokens: HashMap::new(),
            pieces: HashMap::new(),
        }
    }

    pub(in super::super) fn length(&self) -> usize {
        self.length
    }

    pub(in super::super) fn different_tokens(&self) -> usize {
        self.tokens.len()
    }

    /// How many different ones there are among all runs of a few tokens. In a list of
    /// similar statements, there are about as many as one statement has tokens.
    pub(in super::super) fn different_pieces(&self) -> usize {
        self.pieces.len()
    }

    pub(in super::super) fn has(&self, token: u64) -> bool {
        self.tokens.contains_key(&token)
    }

    /// Count the window at `start` of the sequence with this index.
    pub(super) fn move_to(&mut self, index: usize, sequence: &[u64], start: usize) {
        let old = self.place.replace((index, start));
        let near = old.filter(|old| {
            old.0 == index && old.1 <= start && start < old.1.saturating_add(self.length)
        });
        let Some((_, old)) = near else {
            self.tokens.clear();
            self.pieces.clear();
            self.count(&sequence[start..start + self.length], 0);
            return;
        };
        for token in &sequence[old..start] {
            remove(&mut self.tokens, token);
        }
        for piece in pieces(&sequence[old..start + PIECE - 1]) {
            remove(&mut self.pieces, &piece);
        }
        let end = old + self.length;
        let added = &sequence[end + 1 - PIECE..start + self.length];
        self.count(added, PIECE - 1);
    }

    /// Count all pieces in `tokens`, and the tokens but for the first ones.
    fn count(&mut self, tokens: &[u64], known: usize) {
        for token in &tokens[known..] {
            *self.tokens.entry(*token).or_default() += 1;
        }
        for piece in pieces(tokens) {
            *self.pieces.entry(piece).or_default() += 1;
        }
    }
}

fn pieces(tokens: &[u64]) -> impl Iterator<Item = [u64; PIECE]> + '_ {
    let pieces = tokens.windows(PIECE);
    pieces.map(|piece| std::array::from_fn(|index| piece[index]))
}

fn remove<K: Hash + Eq>(counts: &mut HashMap<K, usize>, item: &K) {
    if let Some(count) = counts.get_mut(item) {
        *count -= 1;
        if *count == 0 {
            counts.remove(item);
        }
    }
}

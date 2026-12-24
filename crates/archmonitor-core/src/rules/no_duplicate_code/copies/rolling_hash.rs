/// A base for the rolling hash. Any large odd number works, because equal hashes are
/// compared token by token.
const BASE: u64 = 0x9E37_79B9_7F4A_7C15;

/// The hash of each window of `length` tokens, with its start.
pub(super) struct RollingHash<'a> {
    tokens: &'a [u64],
    length: usize,
    start: usize,
    hash: u64,
    /// The weight of the token that leaves the window.
    weight: u64,
}

impl<'a> RollingHash<'a> {
    pub(super) fn new(tokens: &'a [u64], length: usize) -> Self {
        let first = tokens.get(..length).unwrap_or_default();
        // A length that no file has can be too large to count to.
        let length_in_use = if first.is_empty() { 0 } else { length };
        Self {
            tokens,
            length,
            start: 0,
            hash: first.iter().fold(0, |hash: u64, token| {
                hash.wrapping_mul(BASE).wrapping_add(*token)
            }),
            weight: (1..length_in_use).fold(1, |weight: u64, _| weight.wrapping_mul(BASE)),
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

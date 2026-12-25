/// A base for the rolling hash. It has 128 bits, so that no two windows of a project have
/// the same hash by chance. Comparing them token by token takes long for long windows.
const BASE: u128 = 0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C835;

/// The hash of each window of `length` tokens, with its start.
pub(super) struct RollingHash<'a> {
    tokens: &'a [u64],
    length: usize,
    start: usize,
    hash: u128,
    /// The weight of the token that leaves the window.
    weight: u128,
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
            hash: first.iter().fold(0, |hash: u128, token| {
                hash.wrapping_mul(BASE).wrapping_add(spread(*token))
            }),
            weight: (1..length_in_use).fold(1, |weight: u128, _| weight.wrapping_mul(BASE)),
        }
    }
}

impl Iterator for RollingHash<'_> {
    type Item = (usize, u128);

    fn next(&mut self) -> Option<Self::Item> {
        let end = self.start + self.length;
        if end > self.tokens.len() {
            return None;
        }
        let current = (self.start, self.hash);
        if let Some(next) = self.tokens.get(end) {
            let leaving = spread(self.tokens[self.start]).wrapping_mul(self.weight);
            self.hash = self.hash.wrapping_sub(leaving);
            self.hash = self.hash.wrapping_mul(BASE).wrapping_add(spread(*next));
        }
        self.start += 1;
        Some(current)
    }
}

/// A token over all 128 bits. The low bits of a product depend on low bits only, so
/// without this they would say little.
fn spread(token: u64) -> u128 {
    let mixed = (token ^ (token >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    let mixed = mixed ^ (mixed >> 32);
    (u128::from(token) << 64) | u128::from(mixed)
}

/// The hash is a remainder by this prime number. The remainder by a power of two would
/// be the same for some long texts of only two different tokens.
const PRIME: u64 = (1 << 61) - 1;

/// Two bases for two hashes, so that no two windows of a project have the same ones by
/// chance. Comparing them token by token takes long for long windows.
const BASES: [u64; 2] = [0x1E37_79B9_7F4A_7C15, 0x139C_C060_5CED_C835];

/// The hash of each window of `length` tokens, with its start.
pub(super) struct RollingHash<'a> {
    tokens: &'a [u64],
    length: usize,
    start: usize,
    hashes: [u64; 2],
    /// The weights of the token that leaves the window.
    weights: [u64; 2],
}

impl<'a> RollingHash<'a> {
    pub(super) fn new(tokens: &'a [u64], length: usize) -> Self {
        let first = tokens.get(..length).unwrap_or_default();
        // A length that no file has can be too large to count to.
        let length_in_use = if first.is_empty() { 0 } else { length };
        let hash = |which: usize| {
            let numbers = first.iter().map(|token| spread(*token)[which]);
            numbers.fold(0, |hash, number| add(times(hash, BASES[which]), number))
        };
        let weight = |base: u64| (1..length_in_use).fold(1, |weight, _| times(weight, base));
        Self {
            tokens,
            length,
            start: 0,
            hashes: [hash(0), hash(1)],
            weights: BASES.map(weight),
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
        let [high, low] = self.hashes.map(u128::from);
        let current = (self.start, high << 64 | low);
        if let Some(next) = self.tokens.get(end) {
            let (leaving, next) = (spread(self.tokens[self.start]), spread(*next));
            for (which, hash) in self.hashes.iter_mut().enumerate() {
                let leaving = times(leaving[which], self.weights[which]);
                let kept = add(*hash, PRIME - leaving);
                *hash = add(times(kept, BASES[which]), next[which]);
            }
        }
        self.start += 1;
        Some(current)
    }
}

/// A number below the prime for each of the hashes. Two tokens that share one of them do
/// not share the other.
fn spread(token: u64) -> [u64; 2] {
    let mixed = (token ^ (token >> 32)).wrapping_mul(0xD6E8_FEB8_6659_FD93);
    [token % PRIME, (mixed ^ (mixed >> 32)) % PRIME]
}

fn add(left: u64, right: u64) -> u64 {
    let sum = left + right;
    if sum >= PRIME {
        sum - PRIME
    } else {
        sum
    }
}

fn times(left: u64, right: u64) -> u64 {
    let product = u128::from(left) * u128::from(right);
    let low = (product & u128::from(PRIME)) as u64;
    add(low, (product >> 61) as u64)
}

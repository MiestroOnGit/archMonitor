//! A few numbers that tell code again, also if only a part of it is left.

use crate::graph::Token;
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::ops::Range;

/// How many tokens one fingerprint stands for.
pub(super) const LENGTH: usize = 5;

/// One of this many in a row is kept, the smallest. So a part of the code has the same
/// ones as the whole. Any part of 20 tokens has one, and no rule asks for less.
const CHOICE: usize = 16;

const BASE: u64 = 0x9E37_79B9_7F4A_7C15;

/// The fingerprints in `part`, with their places. A baseline has 24 bits of each. What is
/// left of a copy beside another one can be too short to have any.
pub(super) fn of_part(tokens: &[Token], part: &Range<usize>) -> BTreeSet<(usize, u32)> {
    let runs = tokens[part.clone()].windows(LENGTH);
    let all: Vec<(usize, u32)> = (part.start..).zip(runs.map(fingerprint)).collect();
    let choices = all.windows(CHOICE);
    let smallest = choices.filter_map(|choice| {
        let prints = choice.iter().copied();
        prints.min_by_key(|(place, print)| (*print, Reverse(*place)))
    });
    smallest.collect()
}

fn fingerprint(tokens: &[Token]) -> u32 {
    let hash = tokens.iter().fold(0_u64, |hash, token| {
        let hash = (hash ^ token.text).wrapping_mul(BASE);
        hash ^ (hash >> 32)
    });
    (hash >> 40) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use archmonitor_plugin_api::TokenKind;

    #[test]
    fn a_part_has_no_fingerprints_that_the_whole_has_not() {
        let token = |index: u64| Token {
            text: index * index % 101,
            line: 1,
            kind: TokenKind::Name,
            in_test: false,
        };
        let tokens: Vec<Token> = (0..300).map(token).collect();
        let whole = of_part(&tokens, &(0..300));
        assert!(whole.len() < 80, "{}", whole.len());
        for start in 0..280 {
            for end in [start + 20, 300] {
                let part = of_part(&tokens, &(start..end));
                assert!(!part.is_empty() && part.is_subset(&whole), "{start} {end}");
            }
        }
    }
}

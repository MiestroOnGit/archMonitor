use super::rolling_hash::RollingHash;
use super::*;

/// Different numbers for each seed.
fn code(seed: u64, length: u64) -> Vec<u64> {
    (0..length).map(|index| seed * 1000 + index).collect()
}

/// Each copy as (sequence, start, end), the largest one first, and their surplus.
type Found = (Vec<(usize, usize, usize)>, usize);

fn is_table(window: &Variety) -> bool {
    window.different_tokens() == 1
}

fn pass(sequences: &[Vec<u64>], min: usize) -> Pass {
    Pass {
        sequences: sequences.to_vec(),
        asks: vec![true; sequences.len()],
        errors: vec![false; sequences.len()],
        min,
        is_table,
    }
}

fn found(sequences: &[Vec<u64>]) -> Vec<Found> {
    let place = |block: &Block| (block.sequence, block.start, block.end);
    let copies = find(&[pass(sequences, 10)]).into_iter();
    let with_places = copies.map(|copies| {
        let others = copies.others.iter().map(place);
        let places = [place(&copies.largest)].into_iter().chain(others);
        (places.collect(), copies.surplus())
    });
    with_places.collect()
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
fn a_part_at_another_place_belongs_to_the_copies_in_any_order() {
    let whole = [code(1, 20), code(2, 20), code(3, 20)].concat();
    let part = [code(4, 5), code(2, 20)].concat();
    let expected = (vec![(0, 0, 60), (1, 0, 60), (2, 5, 25)], 80);
    assert_eq!(
        found(&[whole.clone(), whole.clone(), part.clone()]),
        [expected]
    );
    let expected = (vec![(1, 0, 60), (0, 5, 25), (2, 0, 60)], 80);
    assert_eq!(found(&[part, whole.clone(), whole]), [expected]);
}

#[test]
fn parts_with_different_partners_are_apart() {
    let both = [code(1, 20), code(9, 3), code(2, 20)].concat();
    let sequences = [both, code(1, 20), code(2, 20)];
    let first = (vec![(0, 0, 20), (1, 0, 20)], 20);
    let second = (vec![(0, 23, 43), (2, 0, 20)], 20);
    assert_eq!(found(&sequences), [first, second]);
}

#[test]
fn many_copies_with_a_change_in_each_are_one_finding() {
    let copy = |changed: u64| -> Vec<u64> {
        let lines = 0..40;
        let line = |index| code(if index == changed { 100 + index } else { index }, 5);
        lines.flat_map(line).collect()
    };
    let sequences: Vec<_> = (0..40).map(copy).collect();
    let copies = find(&[pass(&sequences, 10)]);
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].others.len(), 39);
}

#[test]
fn an_added_line_that_ends_like_the_one_before_leaves_one_block() {
    let ending = code(8, 4);
    let old = [code(1, 12), ending.clone(), code(3, 12)].concat();
    let new = [code(1, 12), ending.clone(), code(5, 3), ending, code(3, 12)];
    let expected = (vec![(1, 0, 35), (0, 0, 28)], 28);
    assert_eq!(found(&[old, new.concat()]), [expected]);
}

/// Numbers that look random, and are the same in each run.
struct Numbers(u64);

impl Numbers {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % limit
    }

    /// Sequences of a few pieces, so that they have much in common.
    fn sequences(&mut self) -> Vec<Vec<u64>> {
        let count = 2 + self.below(4);
        let sequence = |numbers: &mut Self| {
            let pieces = 1 + numbers.below(5);
            let piece = |_| code(numbers.below(6), 3 + numbers.below(14));
            (0..pieces).flat_map(piece).collect()
        };
        (0..count).map(|_| sequence(self)).collect()
    }
}

#[test]
fn the_order_of_the_sequences_does_not_matter() {
    let mut numbers = Numbers(7);
    for _ in 0..2_000 {
        let sequences = numbers.sequences();
        let last = sequences.len() - 1;
        let mut reversed = sequences.clone();
        reversed.reverse();
        let sorted = |found: Vec<Found>, turn: bool| {
            let mut all = found;
            for (places, _) in &mut all {
                let turned = places.iter_mut().filter(|_| turn);
                turned.for_each(|place| place.0 = last - place.0);
                places.sort_unstable();
            }
            all.sort_unstable();
            all
        };
        assert_eq!(
            sorted(found(&sequences), false),
            sorted(found(&reversed), true),
            "{sequences:?}"
        );
    }
}

/// The tokens that are in copies, as pairs of a sequence and a place in it.
fn marked(copies: &[Copies]) -> BTreeSet<(usize, usize)> {
    let blocks = copies
        .iter()
        .flat_map(|it| it.others.iter().chain([&it.largest]));
    let parts = blocks.flat_map(|block| {
        let parts = block.parts.iter().cloned();
        parts.map(|part| (block.sequence, part))
    });
    let tokens = parts.flat_map(|(sequence, part)| part.map(move |at| (sequence, at)));
    tokens.collect()
}

#[test]
fn without_one_sequence_the_others_mark_no_more() {
    let mut numbers = Numbers(11);
    for _ in 0..2_000 {
        let sequences = numbers.sequences();
        let before = marked(&find(&[pass(&sequences, 10)]));
        for gone in 0..sequences.len() {
            let mut fewer = sequences.clone();
            fewer[gone].clear();
            let after = marked(&find(&[pass(&fewer, 10)]));
            assert!(after.is_subset(&before), "{gone} of {sequences:?}");
        }
    }
}

#[test]
fn no_token_is_in_a_finding_twice() {
    let mut numbers = Numbers(5);
    for _ in 0..2_000 {
        let sequences = numbers.sequences();
        for copies in find(&[pass(&sequences, 10)]) {
            let tokens = copies.all().map(Block::tokens).sum::<usize>();
            assert_eq!(marked(&[copies]).len(), tokens, "{sequences:?}");
        }
    }
}

#[test]
fn a_finding_has_only_copies_of_the_block_that_it_names() {
    let pair = |left, right| [code(left, 30), code(right, 30)].concat();
    let sequences = [pair(1, 2), pair(1, 2), pair(2, 3), pair(3, 4), code(4, 20)];
    let found = found(&sequences);
    let files = |found: &Found| found.0.iter().map(|it| it.0).collect::<Vec<_>>();
    let files: Vec<_> = found.iter().map(files).collect();
    assert_eq!(files, [vec![0, 1, 2], vec![2, 3], vec![3, 4]]);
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

/// Texts of two tokens in which each half is the other one's half. By a power of two, a
/// rolling hash has the same remainder for both.
#[test]
fn long_texts_that_differ_everywhere_are_no_copies() {
    let rest = code(3, 4_096);
    let text = |swap: u32| -> Vec<u64> {
        let tokens = (0_u32..32_768).map(|at| u64::from((at.count_ones() + swap) % 2));
        tokens.chain(rest.iter().copied()).collect()
    };
    let (left, right) = (text(0), text(1));
    let hash = |tokens: &[u64]| RollingHash::new(tokens, 32_768).next();
    assert_ne!(hash(&left), hash(&right));
    let sequences = [left, right];
    assert!(find(&[pass(&sequences, 32_768)]).is_empty());
}

#[test]
fn the_window_that_moves_on_has_the_hash_of_a_new_one() {
    let tokens = [
        code(1, 40),
        vec![u64::MAX, 0, (1 << 61) - 1, 1 << 61],
        code(2, 40),
    ]
    .concat();
    for (start, hash) in RollingHash::new(&tokens, 10) {
        let alone = RollingHash::new(&tokens[start..start + 10], 10).next();
        assert_eq!(alone, Some((0, hash)));
    }
}

#[test]
fn a_larger_copy_counts_no_more_than_the_block_it_is_a_copy_of() {
    let long = code(1, 50);
    let middle = [code(2, 4), code(1, 26)].concat();
    let short = middle[..23].to_vec();
    let sequences = [long.clone(), long, middle, short];
    let found = find(&[pass(&sequences, 20)]);
    let surplus: Vec<usize> = found.iter().map(Copies::surplus).collect();
    assert_eq!(surplus, [80, 23]);
    assert_eq!((found[1].largest.sequence, found[1].others.len()), (3, 1));
}

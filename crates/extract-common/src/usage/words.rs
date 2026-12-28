//! Words that may name a function, where no syntax tree says so.

use archmonitor_plugin_api::{NameUse, UseTarget};
use std::ops::Range;

/// A use of the name at these bytes.
pub fn use_of(name: Range<usize>, arguments: Option<usize>, target: UseTarget) -> NameUse {
    NameUse {
        start: name.start as u32,
        length: name.len() as u32,
        arguments: arguments.map(|count| count as u32),
        target,
    }
}

/// Every word of `text`, which starts at `offset` in its file.
pub fn words_in(text: &str, offset: usize) -> impl Iterator<Item = NameUse> + '_ {
    let is_word = |ch: char| ch.is_alphanumeric() || ch == '_' || ch == '$';
    let mut at = 0;
    std::iter::from_fn(move || {
        let start = at + text[at..].find(is_word)?;
        let length = text[start..].find(|ch| !is_word(ch));
        at = length.map_or(text.len(), |length| start + length);
        let name = offset + start..offset + at;
        Some(use_of(name, None, UseTarget::Unknown))
    })
    .filter(move |word| {
        let first = text.as_bytes()[word.start as usize - offset];
        !first.is_ascii_digit()
    })
}

/// The words of `original` that are not in the form of it that a grammar reads, such as the
/// markup of a component or the arguments of a macro. A byte has the same place in both.
pub fn words_left_out<'a>(
    original: &'a str,
    readable: &'a str,
) -> impl Iterator<Item = NameUse> + 'a {
    let is_changed = original.len() == readable.len() && original != readable;
    let words = words_in(if is_changed { original } else { "" }, 0);
    words.filter(|word| {
        let place = word.start as usize..(word.start + word.length) as usize;
        original.as_bytes()[place.clone()] != readable.as_bytes()[place]
    })
}

/// The names in the text of a string. `"getTotal"` and `"com.shop.Cart#total"` may be how
/// a framework finds a function, and a sentence is not.
pub fn names_in_text(text: &str, offset: usize) -> impl Iterator<Item = NameUse> + '_ {
    let is_name = !text.contains(char::is_whitespace);
    words_in(if is_name { text } else { "" }, offset)
}

#[cfg(test)]
mod tests {
    use super::{names_in_text, words_in};

    #[test]
    fn words_keep_their_places() {
        let found: Vec<_> = words_in("a1 = b(2, $c);", 10).collect();
        let places: Vec<_> = found.iter().map(|it| (it.start, it.length)).collect();
        assert_eq!(places, [(10, 2), (15, 1), (20, 2)]);
    }

    #[test]
    fn a_sentence_names_no_function() {
        assert_eq!(names_in_text("shop.Cart#total", 0).count(), 3);
        assert_eq!(names_in_text("the total of it", 0).count(), 0);
    }
}

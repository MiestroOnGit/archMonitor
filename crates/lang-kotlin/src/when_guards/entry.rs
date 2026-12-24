//! How far a line is into an entry of a `when`, as far as a guard can tell.

/// Words that cannot end a condition, because an expression or a type follows
/// them.
const OPERATORS: &[&[u8]] = &[b"as", b"if", b"in", b"is", b"return", b"throw"];

/// How far a line is into an entry.
#[derive(Clone, Copy)]
pub(super) enum Entry {
    /// Before any `if` and before the `->`.
    Condition {
        /// Whether the last token can end the condition: a value, or `else`.
        is_complete: bool,
        /// How many `<` of a type wait for their `>`. None outside a type, where
        /// `<` and `>` compare.
        angles: Option<u32>,
    },
    /// In the guard that starts here.
    Guard(usize),
    /// Past the `->`, or past an `if` that is no guard. A condition may hold an
    /// `if` expression, and no guard follows one.
    Rest,
}

impl Default for Entry {
    fn default() -> Self {
        Self::Condition {
            is_complete: false,
            angles: None,
        }
    }
}

impl Entry {
    pub(super) fn pass_word(&mut self, word: &[u8]) {
        if let Self::Condition {
            is_complete,
            angles,
        } = self
        {
            // A name right behind a value is an infix function, as in `1 shl 2`.
            *is_complete = !*is_complete && !OPERATORS.contains(&word);
            if matches!(word, b"is" | b"as") {
                *angles = Some(0);
            }
        }
    }

    pub(super) fn pass_punctuation(&mut self, byte: u8) {
        let Self::Condition {
            is_complete,
            angles,
        } = self
        else {
            return;
        };
        *is_complete = match byte {
            b')' | b']' | b'}' => true,
            // `x!!` and `String?` are as complete as `x` and `String`.
            b'!' | b'?' => *is_complete,
            // The end of `List<*>`, and not the operator of `a > b`.
            b'>' => angles.is_some_and(|angles| angles > 0),
            _ => false,
        };
        *angles = match (byte, *angles) {
            (b'<', Some(open)) => Some(open + 1),
            (b'>', Some(open)) => Some(open.saturating_sub(1)),
            // The next condition of the entry starts outside a type.
            (b',', Some(0)) => None,
            (_, angles) => angles,
        };
    }

    /// Pass a string, which is a value, or an `else`, which is one when it is the
    /// `else` of an entry.
    pub(super) fn complete(&mut self, is_end: bool) {
        if let Self::Condition { is_complete, .. } = self {
            *is_complete = is_end;
        }
    }

    /// Pass an `if` that is no guard.
    pub(super) fn end(&mut self) {
        if let Self::Condition { .. } = self {
            *self = Self::Rest;
        }
    }
}

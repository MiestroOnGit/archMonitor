//! The patterns of a `.gitignore`, with the meaning that they have to Git. Globs from
//! a library read some of them differently: Git knows no `{a,b}`, for one. A file that
//! only archMonitor takes for ignored would go unchecked.

/// A pattern, split into the parts that match on their own.
pub(super) struct Pattern(Vec<Part>);

enum Part {
    Byte(u8),
    /// `?`, or a class such as `[a-z]`. Neither matches a `/`.
    OneOf(Box<[bool; 256]>),
    /// `*`: any bytes up to the next `/`.
    Star,
    /// `**/`: any number of directories, or none.
    Directories,
    /// `**` at the end: everything below.
    Everything,
}

impl Pattern {
    /// `None` for a pattern that matches nothing, such as one with an unclosed `[`.
    pub(super) fn parse(pattern: &[u8]) -> Option<Self> {
        let mut parts = Vec::new();
        let mut rest = pattern;
        while let Some((&byte, after)) = rest.split_first() {
            rest = after;
            let part = match byte {
                b'*' => {
                    rest = read_stars(&mut parts, after);
                    continue;
                }
                b'?' => one_of(|byte| byte != b'/'),
                b'[' => {
                    let (class, after) = read_class(after)?;
                    rest = after;
                    class
                }
                b'\\' => {
                    let (&escaped, after) = after.split_first()?;
                    rest = after;
                    Part::Byte(escaped)
                }
                byte => Part::Byte(byte),
            };
            parts.push(part);
        }
        Some(Self(parts))
    }

    /// Whether the pattern matches all of `text`, a path with `/` between its names.
    pub(super) fn matches(&self, text: &[u8]) -> bool {
        let (mut part, mut at) = (0, 0);
        // Where to go on when the last `*`, or the last `**`, has to take more.
        let mut star = None;
        let mut deep = None;
        loop {
            match self.0.get(part) {
                None if at == text.len() => return true,
                Some(Part::Everything) => return true,
                Some(Part::Star) => {
                    part += 1;
                    star = Some((part, at));
                    continue;
                }
                Some(Part::Directories) => {
                    part += 1;
                    deep = Some((part, at));
                    star = None;
                    continue;
                }
                Some(one) if text.get(at).is_some_and(|byte| one.takes(*byte)) => {
                    part += 1;
                    at += 1;
                    continue;
                }
                _ => {}
            }
            let longer = star.and_then(|(part, at)| Some((part, after_byte(text, at)?)));
            if longer.is_some() {
                star = longer;
            } else {
                star = None;
                deep = deep.and_then(|(part, at)| Some((part, after_directory(text, at)?)));
            }
            match star.or(deep) {
                Some(next) => (part, at) = next,
                None => return false,
            }
        }
    }
}

impl Part {
    fn takes(&self, byte: u8) -> bool {
        match self {
            Part::Byte(own) => *own == byte,
            Part::OneOf(bytes) => bytes[usize::from(byte)],
            Part::Star | Part::Directories | Part::Everything => false,
        }
    }
}

/// The place after the byte at `at`, unless that is a `/`.
fn after_byte(text: &[u8], at: usize) -> Option<usize> {
    text.get(at).filter(|byte| **byte != b'/').map(|_| at + 1)
}

/// The place after the next `/`.
fn after_directory(text: &[u8], at: usize) -> Option<usize> {
    let slash = text[at..].iter().position(|byte| *byte == b'/')?;
    Some(at + slash + 1)
}

fn one_of(is_member: impl Fn(u8) -> bool) -> Part {
    let mut bytes = Box::new([false; 256]);
    for byte in 0..=u8::MAX {
        bytes[usize::from(byte)] = is_member(byte);
    }
    Part::OneOf(bytes)
}

/// Read the stars that follow a first one. Two or more of them cross a `/` if they are
/// a whole name of the path.
fn read_stars<'a>(parts: &mut Vec<Part>, after_first: &'a [u8]) -> &'a [u8] {
    let more = after_first.iter().take_while(|byte| **byte == b'*').count();
    let rest = &after_first[more..];
    let before = parts.last();
    let starts_name = matches!(before, None | Some(Part::Byte(b'/') | Part::Directories));
    match rest {
        [] if more > 0 && starts_name => parts.push(Part::Everything),
        [b'/', rest @ ..] if more > 0 && starts_name => {
            parts.push(Part::Directories);
            return rest;
        }
        // With the `/` escaped, Git wants at least one directory.
        [b'\\', b'/', rest @ ..] if more > 0 && starts_name => {
            parts.extend([Part::Star, Part::Byte(b'/'), Part::Directories]);
            return rest;
        }
        _ => parts.push(Part::Star),
    }
    rest
}

/// Read a class from behind its `[`. `None` if it has no end, or names a set such as
/// `[:alpha:]` that Git does not know.
fn read_class(mut rest: &[u8]) -> Option<(Part, &[u8])> {
    let negated = matches!(rest.first(), Some(b'!' | b'^'));
    rest = &rest[usize::from(negated)..];
    let mut members = [false; 256];
    // The byte that a `-` would start a range from.
    let mut start = None;
    let mut is_first = true;
    loop {
        let (from, to, after) = match rest {
            [b']', rest @ ..] if !is_first => {
                let matches = |byte| byte != b'/' && members[usize::from(byte)] != negated;
                return Some((one_of(matches), rest));
            }
            [b'-', end, ..] if start.is_some() && *end != b']' => {
                let (end, after) = read_escaped(&rest[1..])?;
                (start.take()?, end, after)
            }
            [b'[', b':', after @ ..] => match read_named_set(after)? {
                Some((set, after)) => {
                    (0..=u8::MAX)
                        .filter(|byte| set(*byte))
                        .for_each(|byte| members[usize::from(byte)] = true);
                    (start, is_first, rest) = (None, false, after);
                    continue;
                }
                None => {
                    start = Some(b'[');
                    (b'[', b'[', &rest[1..])
                }
            },
            _ => {
                let (byte, after) = read_escaped(rest)?;
                start = Some(byte);
                (byte, byte, after)
            }
        };
        // A range that runs backwards has no members.
        for byte in from..=to {
            members[usize::from(byte)] = true;
        }
        is_first = false;
        rest = after;
    }
}

fn read_escaped(bytes: &[u8]) -> Option<(u8, &[u8])> {
    match bytes {
        [b'\\', byte, rest @ ..] => Some((*byte, rest)),
        [b'\\'] | [] => None,
        [byte, rest @ ..] => Some((*byte, rest)),
    }
}

type IsMember = fn(u8) -> bool;

/// Read a set such as `alpha:]`, from behind its `[:`. The outer `None` means that the
/// class is not valid, and the inner one that the `[` stands for itself.
fn read_named_set(bytes: &[u8]) -> Option<Option<(IsMember, &[u8])>> {
    let end = bytes.iter().position(|byte| *byte == b']')?;
    let Some(name) = bytes[..end].strip_suffix(b":") else {
        return Some(None);
    };
    let set: IsMember = match name {
        b"alnum" => |byte| byte.is_ascii_alphanumeric(),
        b"alpha" => |byte| byte.is_ascii_alphabetic(),
        b"blank" => |byte| matches!(byte, b' ' | b'\t'),
        b"cntrl" => |byte| byte.is_ascii_control(),
        b"digit" => |byte| byte.is_ascii_digit(),
        b"graph" => |byte| byte.is_ascii_graphic(),
        b"lower" => |byte| byte.is_ascii_lowercase(),
        b"print" => |byte| byte == b' ' || byte.is_ascii_graphic(),
        b"punct" => |byte| byte.is_ascii_punctuation(),
        b"space" => |byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'),
        b"upper" => |byte| byte.is_ascii_uppercase(),
        b"xdigit" => |byte| byte.is_ascii_hexdigit(),
        _ => return None,
    };
    Some(Some((set, &bytes[end + 1..])))
}

//! The parts of the Protocol Buffers format that an index needs.

/// The value of a field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Value<'a> {
    Number(u64),
    /// Text, a message, or a packed list of numbers.
    Bytes(&'a [u8]),
}

impl<'a> Value<'a> {
    pub(super) fn bytes(self) -> &'a [u8] {
        match self {
            Value::Bytes(bytes) => bytes,
            Value::Number(_) => &[],
        }
    }

    pub(super) fn text(self) -> String {
        String::from_utf8_lossy(self.bytes()).into_owned()
    }

    pub(super) fn number(self) -> u32 {
        match self {
            Value::Number(number) => u32::try_from(number).unwrap_or(u32::MAX),
            Value::Bytes(_) => 0,
        }
    }

    /// The numbers of a repeated field, which may be packed in one value or not.
    pub(super) fn numbers(self) -> Vec<u32> {
        match self {
            Value::Number(_) => vec![self.number()],
            Value::Bytes(mut rest) => {
                let next = || take_number(&mut rest);
                let numbers = std::iter::from_fn(next).map(Value::Number);
                numbers.map(Value::number).collect()
            }
        }
    }
}

/// The fields of a message, by their numbers. The last one is `None` if the message ends
/// too early or is something else.
pub(super) fn fields(mut rest: &[u8]) -> impl Iterator<Item = Option<(u64, Value<'_>)>> {
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let field = take_field(&mut rest);
        if field.is_none() {
            rest = &[];
        }
        Some(field)
    })
}

fn take_field<'a>(rest: &mut &'a [u8]) -> Option<(u64, Value<'a>)> {
    let key = take_number(rest)?;
    let value = match key & 7 {
        0 => Value::Number(take_number(rest)?),
        1 => Value::Bytes(take(rest, 8)?),
        2 => {
            let length = usize::try_from(take_number(rest)?).ok()?;
            Value::Bytes(take(rest, length)?)
        }
        5 => Value::Bytes(take(rest, 4)?),
        _ => return None,
    };
    Some((key >> 3, value))
}

fn take<'a>(rest: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (taken, after) = rest.split_at_checked(length)?;
    *rest = after;
    Some(taken)
}

/// Seven bits in each byte, the lowest first. The top bit says that more follow.
fn take_number(rest: &mut &[u8]) -> Option<u64> {
    let mut number = 0;
    for shift in (0..64).step_by(7) {
        let byte = take(rest, 1)?[0];
        number |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(number);
        }
    }
    None
}

pub(super) fn producer(metadata: Value<'_>) -> Option<(String, String)> {
    let mut tool = (String::new(), String::new());
    for field in fields(metadata.bytes()) {
        let (2, info) = field? else {
            continue;
        };
        for entry in fields(info.bytes()) {
            match entry? {
                (1, name) => tool.0 = name.text(),
                (2, version) => tool.1 = version.text(),
                _ => {}
            }
        }
    }
    Some(tool)
}

/// The root in the metadata of an index, without `file://`.
pub(super) fn root_in(metadata: Value<'_>) -> Option<String> {
    let mut root = String::new();
    for field in fields(metadata.bytes()) {
        if let (3, uri) = field? {
            let uri = uri.text();
            let path = uri.strip_prefix("file://").map(decode_uri).unwrap_or(uri);
            root = path.replace('\\', "/");
        }
    }
    Some(root)
}

/// Project roots are file URIs, but document paths are already file names.
fn decode_uri(path: &str) -> String {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = tail
            .get(..2)
            .and_then(|pair| std::str::from_utf8(pair).ok());
        let byte = hex.and_then(|pair| u8::from_str_radix(pair, 16).ok());
        if let Some(value) = byte.filter(|_| first == b'%') {
            bytes.push(value);
            rest = &tail[2..];
        } else {
            bytes.push(first);
            rest = tail;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::{fields, Value};

    #[test]
    fn reads_numbers_and_bytes() {
        let message = [0x08, 0xac, 0x02, 0x12, 0x02, b'h', b'i'];
        let found: Vec<_> = fields(&message).collect();
        let expected = [
            Some((1, Value::Number(300))),
            Some((2, Value::Bytes(b"hi"))),
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn repeated_numbers_may_be_packed() {
        assert_eq!(Value::Bytes(&[3, 0xac, 0x02]).numbers(), [3, 300]);
        assert_eq!(Value::Number(3).numbers(), [3]);
    }

    #[test]
    fn a_message_that_is_cut_off_ends_with_none() {
        let found: Vec<_> = fields(&[0x12, 0x05, b'h']).collect();
        assert_eq!(found, [None]);
        let endless = [0xff; 12];
        assert_eq!(fields(&endless).count(), 1);
    }
}

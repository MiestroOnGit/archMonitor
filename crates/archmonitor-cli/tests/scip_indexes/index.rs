//! Write small indexes in the format of <https://github.com/scip-code/scip>.

const DEFINITION: u64 = 1;

/// What an index says about one file.
pub(crate) struct Document {
    pub(crate) path: String,
    /// What the columns count: 1 for bytes, 2 for UTF-16 units, 3 for characters.
    pub(crate) encoding: u64,
    pub(crate) relations: Vec<Vec<u8>>,
    occurrences: Vec<Vec<u8>>,
}

impl Document {
    pub(crate) fn new(path: &str, occurrences: &[Vec<u8>]) -> Self {
        Self {
            path: path.into(),
            encoding: 2,
            relations: Vec::new(),
            occurrences: occurrences.to_vec(),
        }
    }
}

fn width(symbol: &str) -> u32 {
    let name = symbol.trim_end_matches(['#', '.', '(', ')']);
    name.rsplit(['#', '/']).next().unwrap().len() as u32
}

/// The name of a declaration. Lines and columns start at 0.
pub(crate) fn definition(line: u32, column: u32, symbol: &str) -> Vec<u8> {
    token(line, column, column + width(symbol), symbol, true)
}

pub(crate) fn use_of(line: u32, column: u32, symbol: &str) -> Vec<u8> {
    token(line, column, column + width(symbol), symbol, false)
}

pub(crate) fn file(symbol: &str) -> Vec<u8> {
    [bytes(1, symbol.as_bytes()), number(5, 16)].concat()
}

pub(crate) fn token(line: u32, start: u32, end: u32, symbol: &str, definition: bool) -> Vec<u8> {
    let range = [line, start, end].map(|it| varint(it.into()));
    let mut result = [bytes(1, &range.concat()), bytes(2, symbol.as_bytes())].concat();
    if definition {
        result.extend(number(3, DEFINITION));
    }
    result
}

/// That one symbol implements another.
pub(crate) fn relation(symbol: &str, above: &str) -> Vec<u8> {
    let is_implementation = number(3, 1);
    let relation = [bytes(1, above.as_bytes()), is_implementation].concat();
    [bytes(1, symbol.as_bytes()), bytes(4, &relation)].concat()
}

pub(crate) fn index(root: &str, documents: &[Document]) -> Vec<u8> {
    let metadata = bytes(3, root.as_bytes());
    let mut index = bytes(1, &metadata);
    for document in documents {
        let mut message = bytes(1, document.path.as_bytes());
        for occurrence in &document.occurrences {
            message.extend(bytes(2, occurrence));
        }
        for relation in &document.relations {
            message.extend(bytes(3, relation));
        }
        message.extend(number(6, document.encoding));
        index.extend(bytes(2, &message));
    }
    index
}

fn number(field: u64, value: u64) -> Vec<u8> {
    [varint(field << 3), varint(value)].concat()
}

fn bytes(field: u64, value: &[u8]) -> Vec<u8> {
    let key = varint(field << 3 | 2);
    [key, varint(value.len() as u64), value.to_vec()].concat()
}

fn varint(mut value: u64) -> Vec<u8> {
    let mut found = Vec::new();
    while value >= 0x80 {
        found.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    found.push(value as u8);
    found
}

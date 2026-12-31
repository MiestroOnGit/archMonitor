//! Indexes in the SCIP format, which say for each name in the code what it stands for.
//!
//! The compiler of a language or a tool with the same knowledge writes one, as described at
//! <https://github.com/scip-code/scip>.

mod bound;
mod documents;
mod inputs;
mod links;
mod symbol;
#[cfg(test)]
mod tests;
mod wire;

pub(crate) use bound::BoundScip;
pub use bound::ScipCoverage;
pub(crate) use documents::Place;
pub(crate) use inputs::same_build_inputs;
pub use inputs::{is_dotnet_build, scip_build_inputs};
use std::collections::HashMap;
use std::path::PathBuf;
use symbol::last_part;
pub(crate) use symbol::LastPart;
use thiserror::Error;
use wire::{fields, Value};

/// Bits of the roles of an occurrence.
const DEFINITION: u32 = 1;
const FILE: u32 = 16;
const FORWARD_DEFINITION: u32 = 0x40;

/// The kinds of symbols that are methods, of interfaces and others.
const METHOD_KINDS: &[u32] = &[26, 66, 67, 68, 69, 70, 71, 76, 80];

#[derive(Debug, Error)]
pub enum ScipError {
    #[error("cannot read the SCIP index {}: {source}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("{} is no SCIP index, or it is cut off", path.display())]
    Format { path: PathBuf },
}

/// What the indexes of a project say.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scip {
    /// The directory that the documents of each index are relative to, on the machine that
    /// wrote it.
    pub(crate) roots: Vec<String>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) documents: Vec<Document>,
    pub(crate) relations: Vec<Relation>,
    by_name: HashMap<String, usize>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Symbol {
    pub(crate) last: Option<LastPart>,
    kind: u32,
}

/// Relationship flags can be combined. Unused code follows three of them,
/// while only is_implementation can connect two types in the graph.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Relation {
    pub(crate) from: usize,
    pub(crate) to: usize,
    document: Option<usize>,
    flags: u8,
}

impl Relation {
    pub(crate) fn joins_uses(&self) -> bool {
        self.flags & ((1 << 2) | (1 << 3) | (1 << 5)) != 0
    }

    fn is_implementation(&self) -> bool {
        self.flags & (1 << 3) != 0
    }
}

/// What an index says about one file.
#[derive(Clone, Debug, Default)]
pub(crate) struct Document {
    /// Which index has it.
    pub(crate) index: usize,
    /// Relative to the root of that index.
    pub(crate) path: String,
    text: String,
    pub(crate) encoding: Encoding,
    pub(crate) occurrences: Vec<Occurrence>,
}

/// What the columns of a document count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Encoding {
    Utf8,
    #[default]
    Utf16,
    Utf32,
}

/// A name in the code. Lines and columns start at 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Occurrence {
    pub(crate) line: u32,
    pub(crate) column: u32,
    pub(crate) symbol: usize,
    end: (u32, u32),
    roles: u32,
}

impl Occurrence {
    fn is_definition(&self) -> bool {
        self.roles & (DEFINITION | FORWARD_DEFINITION) != 0
    }
}

impl Scip {
    pub(crate) fn read(paths: &[PathBuf]) -> Result<Self, ScipError> {
        let mut scip = Self::default();
        for path in paths {
            let bytes = std::fs::read(path).map_err(|source| ScipError::Read {
                path: path.clone(),
                source,
            })?;
            let read = scip.add_index(&bytes);
            read.ok_or_else(|| ScipError::Format { path: path.clone() })?;
        }
        Ok(scip)
    }

    fn add_index(&mut self, bytes: &[u8]) -> Option<()> {
        // Each index has metadata, so a file without them is another one.
        let mut root = None;
        let mut documents = Vec::new();
        for field in fields(bytes) {
            match field? {
                (1, metadata) => root = Some(root_in(metadata)?),
                (2, document) => documents.push(document),
                (3, information) => self.add_information(information, "", None)?,
                _ => {}
            }
        }
        self.roots.push(root?);
        for document in documents {
            self.add_document(document)?;
        }
        Some(())
    }

    fn add_document(&mut self, message: Value<'_>) -> Option<()> {
        let mut document = Document {
            index: self.roots.len() - 1,
            ..Document::default()
        };
        let mut occurrences = Vec::new();
        let mut information = Vec::new();
        for field in fields(message.bytes()) {
            match field? {
                (1, path) => document.path = path.text().replace('\\', "/"),
                (2, occurrence) => occurrences.push(occurrence),
                (3, symbol) => information.push(symbol),
                (5, text) => document.text = text.text(),
                (6, encoding) => document.encoding = Encoding::from_number(encoding.number()),
                _ => {}
            }
        }
        for message in occurrences {
            let occurrence = self.occurrence(message, &document)?;
            document.occurrences.extend(occurrence);
        }
        for message in information {
            self.add_information(message, &document.scope(), Some(self.documents.len()))?;
        }
        self.documents.push(document);
        Some(())
    }

    /// `Some(None)` for one without a symbol, which only gives a word its color.
    fn occurrence(
        &mut self,
        message: Value<'_>,
        document: &Document,
    ) -> Option<Option<Occurrence>> {
        let mut range = Vec::new();
        let mut typed = None;
        let mut roles = 0;
        let mut symbol = String::new();
        for field in fields(message.bytes()) {
            match field? {
                (1, numbers) => range.extend(numbers.numbers()),
                (2, name) => symbol = name.text(),
                (3, number) => roles = number.number(),
                (tag @ (8 | 9), value) => typed = Some(typed_range(tag, value)?),
                _ => {}
            }
        }
        let (line, column, end) = match (typed, range.as_slice()) {
            (Some(span), _) => span,
            (_, &[line, col, end]) => (line, col, (line, end)),
            (_, &[line, col, last, end]) => (line, col, (last, end)),
            _ => return Some(None),
        };
        if symbol.is_empty() {
            return Some(None);
        }
        Some(Some(Occurrence {
            line,
            column,
            symbol: self.symbol(symbol, &document.scope()),
            end,
            roles,
        }))
    }

    /// Take over which symbols are methods and what they implement.
    /// `scope` tells the local symbols of a document from those of others.
    fn add_information(
        &mut self,
        information: Value<'_>,
        scope: &str,
        document: Option<usize>,
    ) -> Option<()> {
        let mut symbol = String::new();
        let mut related = Vec::new();
        let mut kind = 0;
        for field in fields(information.bytes()) {
            match field? {
                (1, name) => symbol = name.text(),
                (4, relation) => related.extend(related_symbol(relation)?),
                (5, number) => kind = number.number(),
                _ => {}
            }
        }
        if symbol.is_empty() {
            return Some(());
        }
        let from = self.symbol(symbol, scope);
        let info = &mut self.symbols[from];
        if kind != 0 {
            info.kind = if info.kind == 0 || info.kind == kind {
                kind
            } else {
                u32::MAX
            };
        }
        // The name of one in a Go interface looks like that of a variable.
        if METHOD_KINDS.contains(&kind) {
            if let Some(last) = &mut info.last {
                last.is_method = true;
            }
        }
        for (other, flags) in related {
            let to = self.symbol(other, scope);
            self.relations.push(Relation {
                from,
                to,
                document,
                flags,
            });
        }
        Some(())
    }

    /// The index of a symbol. A local one only counts in its document.
    fn symbol(&mut self, name: String, scope: &str) -> usize {
        let last = last_part(&name);
        // scip-clang and scip-python identify files in their symbol descriptors
        // without setting SymbolInformation.kind.
        let file = (name.starts_with("cxx ") && name.contains(" `<file>/") && name.ends_with("`/"))
            || (name.starts_with("scip-python ") && name.ends_with("/__init__:"));
        let key = if name.starts_with("local ") {
            format!("{name} {scope}")
        } else {
            name
        };
        let next = self.symbols.len();
        let found = *self.by_name.entry(key).or_insert(next);
        if found == next {
            self.symbols.push(Symbol {
                last,
                kind: if file { FILE } else { 0 },
            });
        }
        found
    }
}

impl Document {
    fn scope(&self) -> String {
        format!("{} {}", self.index, self.path)
    }
}

impl Encoding {
    fn from_number(number: u32) -> Self {
        match number {
            1 => Encoding::Utf8,
            3 => Encoding::Utf32,
            _ => Encoding::Utf16,
        }
    }

    /// The byte of a line at which a column starts.
    pub(crate) fn byte_in(self, line: &str, column: u32) -> Option<usize> {
        let column = column as usize;
        if self == Encoding::Utf8 || line.is_ascii() {
            return line.is_char_boundary(column).then_some(column);
        }
        let mut passed = 0;
        for (at, ch) in line.char_indices() {
            if passed == column {
                return Some(at);
            }
            passed += match self {
                Encoding::Utf32 => 1,
                _ => ch.len_utf16(),
            };
        }
        (passed == column).then_some(line.len())
    }
}

/// The root in the metadata of an index, without `file://`.
fn root_in(metadata: Value<'_>) -> Option<String> {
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

/// Omitted coordinates in a typed range are zero.
fn typed_range(tag: u64, range: Value<'_>) -> Option<(u32, u32, (u32, u32))> {
    let mut coords = [0; 4];
    for field in fields(range.bytes()) {
        if let (i @ 1..=4, n) = field? {
            coords[i as usize - 1] = n.number();
        }
    }
    let [line, col, third, fourth] = coords;
    let end = if tag == 8 {
        (line, third)
    } else {
        (third, fourth)
    };
    Some((line, col, end))
}

fn related_symbol(relation: Value<'_>) -> Option<Option<(String, u8)>> {
    let mut symbol = None;
    let mut flags = 0;
    for field in fields(relation.bytes()) {
        match field? {
            (1, name) => symbol = Some(name.text()),
            (tag @ 2..=5, flag) if flag.number() != 0 => flags |= 1 << tag,
            _ => {}
        }
    }
    Some(
        symbol
            .filter(|s| !s.is_empty() && flags != 0)
            .map(|s| (s, flags)),
    )
}

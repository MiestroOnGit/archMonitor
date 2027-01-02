//! Regions a frontend can leave out before resolving the names in a build.
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct BuildRegion {
    /// UTF-8 bytes in the original file. Masked bytes keep their line and column.
    pub range: Range<usize>,
    pub condition: Condition,
}

#[derive(Clone, Debug)]
pub enum Condition {
    /// A single-valued option, such as an operating system.
    Equals(String, String),
    /// One of the independent tags, features, or symbols.
    Flag(String),
    Not(Box<Self>),
    All(Vec<Self>),
    Any(Vec<Self>),
    Unknown(String),
}

impl Condition {
    pub fn inverted(self) -> Self {
        Self::Not(Box::new(self))
    }

    pub fn equals(key: &str, value: &str) -> Self {
        Self::Equals(key.to_string(), value.to_string())
    }

    pub fn always(value: bool) -> Self {
        if value {
            Self::All(Vec::new())
        } else {
            Self::Any(Vec::new())
        }
    }
}

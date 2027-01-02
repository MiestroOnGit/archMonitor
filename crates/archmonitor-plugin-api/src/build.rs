//! Regions a frontend can leave out before resolving the names in a build.
use std::ops::Range;

#[derive(Clone, Debug)]
pub struct BuildRegion {
    /// UTF-8 bytes in the original file. Masked bytes keep their line and column.
    pub range: Range<usize>,
    pub condition: Condition,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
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

use serde::Serialize;
use std::path::{Component, Path, PathBuf};

/// A build unit has a stable identity even when two units share the same name.
#[derive(Clone, Debug, Serialize)]
pub struct BuildModule {
    pub manifest: PathBuf,
    pub name: String,
    pub owners: Vec<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub root_namespace: Option<String>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub owner_conditions: std::collections::BTreeMap<PathBuf, Condition>,
    pub references: Vec<BuildReference>,
}

#[derive(Clone, Debug, Serialize)]
pub struct BuildReference {
    pub line: u32,
    pub name: String,
    pub kind: String,
    /// None for a registry or other external dependency.
    pub target: Option<PathBuf>,
    pub condition: Condition,
}

/// Resolve a local reference relative to the declaring project. Paths never trigger I/O.
pub fn manifest_path(manifest: &Path, reference: &str) -> Option<PathBuf> {
    let mut target = manifest.parent()?.to_path_buf();
    let reference = reference.replace('\\', "/");
    for part in Path::new(&reference).components() {
        match part {
            Component::CurDir => continue,
            Component::ParentDir if target.pop() => continue,
            Component::Normal(name) => target.push(name),
            _ => return None,
        }
    }
    Some(PathBuf::from(crate::slash_path(&target)))
}

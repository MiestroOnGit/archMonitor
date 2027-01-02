use crate::{Site, TypeId};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// In-memory evidence for Java and Kotlin files analyzed by separate frontends.
/// Targets are exact declaration spans, never symbols shared across indexes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactSites {
    pub signatures: Vec<(crate::PackageId, ItemUse)>,
    pub uncertain_signatures: Vec<(crate::PackageId, PathBuf, u32, String)>,
    pub uncertain_items: Vec<(crate::PackageId, PathBuf, u32, String)>,
    pub crate_items: Vec<ItemUse>,
    pub declarations: HashMap<Site, TypeId>,
    pub data: HashSet<Site>,
    /// Index in `LanguageFacts::supertypes`.
    pub parents: HashMap<usize, Vec<Site>>,
    /// Candidates at the same precedence, when a parent comes from a star import.
    pub wildcard_parents: HashMap<usize, Vec<String>>,
    /// The imported owner token. Resolve it once both JVM declaration sets are known.
    /// Source file, line and explicit path survive sorting the edges.
    pub imports: HashMap<(PathBuf, u32, String), Site>,
    /// Ordinal across the remaining collaborators on this line of this type.
    /// Every declaration in a wrapper must carry data to exclude the parameter.
    pub parameters: HashMap<(TypeId, u32, usize), Vec<Site>>,
}

/// A reference and the declaration that proves the identity of its target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemUse {
    pub from: crate::PackageId,
    pub file: PathBuf,
    pub line: u32,
    pub name: String,
    pub declaration: PathBuf,
    pub declared_at: u32,
}

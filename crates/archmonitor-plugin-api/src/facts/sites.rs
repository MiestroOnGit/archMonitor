use crate::{Site, TypeId};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// In-memory evidence for Java and Kotlin files analyzed by separate frontends.
/// Targets are exact declaration spans, never symbols shared across indexes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FactSites {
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

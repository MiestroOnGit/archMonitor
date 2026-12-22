use crate::ids::TypeId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The collaborators that one constructor, initializer, or injected member takes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InjectionFact {
    pub type_id: TypeId,
    pub site: InjectionSite,
    pub collaborator_count: u32,
    /// The type of each collaborator as written, or its name when it has no type.
    pub collaborators: Vec<String>,
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InjectionSite {
    Constructor,
    Initializer,
    /// An injected field, property, or method such as a setter. It adds to the
    /// budget of each constructor.
    Field,
}

use crate::PackageId;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoFact {
    pub package: PackageId,
    pub file: PathBuf,
    pub line: u32,
    pub site: GoSite,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoSite {
    Interface {
        owner: PackageId,
        name: String,
    },
    Return {
        function: String,
        name: String,
    },
    Function,
    Value,
    NamedType {
        name: String,
        kind: Option<crate::TypeKind>,
    },
    BlankImport {
        path: String,
        main: bool,
    },
}

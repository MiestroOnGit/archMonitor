use crate::paths::UseItem;
use archmonitor_plugin_api::TypeFact;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PendingUse {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub item: UseItem,
}

#[derive(Clone, Debug)]
pub struct PendingImpl {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub trait_path: Vec<String>,
    pub type_path: Vec<String>,
    pub aliases: Vec<UseItem>,
}

#[derive(Clone, Debug)]
pub struct PendingExtern {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct PendingInjection {
    pub from_module: String,
    pub type_name: String,
    pub type_path: Vec<String>,
    pub aliases: Vec<UseItem>,
    pub collaborators: Vec<String>,
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Default)]
pub struct Collected {
    pub types: Vec<TypeFact>,
    pub uses: Vec<PendingUse>,
    pub impls: Vec<PendingImpl>,
    pub externs: Vec<PendingExtern>,
    pub injections: Vec<PendingInjection>,
}

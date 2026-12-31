use crate::paths::UseItem;
use archmonitor_plugin_api::{Site, SourceLinks, TypeFact};
use extract_common::DataTypes;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PendingUse {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub item: UseItem,
    /// Only a test build compiles this code.
    pub in_test: bool,
}

/// The type in `impl Trait for Type`.
#[derive(Clone, Debug)]
pub enum Implementor {
    /// `path` is empty for a tuple and other types without a name. `text` is only
    /// there when a type outside the project counts too. It does not in
    /// `impl<T: Port> Port for Box<T>`, which needs another implementer.
    Type {
        path: Vec<String>,
        text: Option<String>,
    },
    /// Every type that fits, or an unknown number of them.
    Open,
}

#[derive(Clone, Debug)]
pub struct PendingImpl {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub trait_path: Vec<String>,
    pub trait_site: Option<Site>,
    pub implementor: Implementor,
    pub type_site: Option<Site>,
    pub aliases: Vec<UseItem>,
}

#[derive(Clone, Debug)]
pub struct PendingExtern {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub name: String,
    pub in_test: bool,
}

#[derive(Clone, Debug)]
pub struct PendingInjection {
    pub from_module: String,
    pub type_name: String,
    pub type_path: Vec<String>,
    pub type_site: Option<Site>,
    pub aliases: Vec<UseItem>,
    pub collaborators: Vec<String>,
    pub sites: Vec<Option<Site>>,
    pub file: PathBuf,
    pub line: u32,
}

/// `zero!(Wrapping, u8)`, whose arguments may name a trait to implement.
#[derive(Clone, Debug)]
pub struct MacroCall {
    pub name: String,
    pub words: BTreeSet<String>,
    pub from_module: String,
    pub aliases: Vec<UseItem>,
}

#[derive(Default)]
pub struct Collected {
    pub types: Vec<TypeFact>,
    pub declarations: HashMap<Site, usize>,
    pub uses: Vec<PendingUse>,
    pub impls: Vec<PendingImpl>,
    pub externs: Vec<PendingExtern>,
    pub injections: Vec<PendingInjection>,
    pub data_types: DataTypes,
    /// Macros that implement a trait which their caller names.
    pub trait_macros: HashSet<String>,
    pub macro_calls: Vec<MacroCall>,
}

impl Collected {
    /// A reference must lead to the name token of a Rust declaration we parsed.
    pub fn definition(
        &self,
        links: Option<&dyn SourceLinks>,
        site: Option<&Site>,
    ) -> Option<&TypeFact> {
        let target = links?.definition(site?)?;
        self.types.get(*self.declarations.get(&target)?)
    }
}

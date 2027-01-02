use crate::paths::UseItem;
use archmonitor_plugin_api::{LinkUse, Site, SourceLinks, TypeFact};
use extract_common::DataTypes;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PendingUse {
    pub from_module: String,
    pub from_file: PathBuf,
    pub line: u32,
    pub item: UseItem,
    pub ranges: Vec<std::ops::Range<usize>>,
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
    pub parameters: Vec<Parameter>,
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Clone, Debug)]
pub struct Parameter {
    pub label: String,
    pub spelling: String,
    pub site: Option<Site>,
    pub plain: bool,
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
    pub(crate) signatures: crate::paths::signatures::Signatures,
    pub(crate) visibility: crate::paths::visibility::Visibility,
    pub(crate) qualified_uses: Vec<PendingUse>,
    pub types: Vec<TypeFact>,
    pub declarations: HashMap<Site, usize>,
    pub uses: Vec<PendingUse>,
    pub modules: HashMap<Site, String>,
    pub aliases: Vec<(Site, Site)>,
    pub impls: Vec<PendingImpl>,
    pub externs: Vec<PendingExtern>,
    pub injections: Vec<PendingInjection>,
    pub data_types: DataTypes,
    /// Macros that implement a trait which their caller names.
    pub trait_macros: HashSet<String>,
    pub macro_calls: Vec<MacroCall>,
}

impl Collected {
    /// An alias is transparent only when every hop links to the next name.
    pub fn link_aliases(&mut self, links: &dyn SourceLinks) {
        for (alias, rhs) in &self.aliases {
            links.local_alias(alias, rhs);
        }
        self.data_types.link_aliases(&self.aliases, links);
        DataTypes::include_aliases(&mut self.declarations, &self.aliases, links);
    }

    /// A reference must lead to the name token of a Rust declaration we parsed.
    pub fn definition(
        &self,
        links: Option<&dyn SourceLinks>,
        site: Option<&Site>,
        consumer: LinkUse,
        name: Option<&String>,
    ) -> Option<&TypeFact> {
        let site = site?;
        let local = name.is_some_and(|name| self.data_types.has_alias(&site.file, name));
        let target = links?.reference(site, consumer, local)?;
        self.types.get(*self.declarations.get(&target)?)
    }
}

//! Pending TypeScript facts collected before import and implementation resolution.

use crate::component::ScriptMap;
use archmonitor_plugin_api::{
    InjectionFact, PackageFact, PackageId, Site, SourceLinks, TypeFact, TypeId,
};
use extract_common::{ecma::PendingImport, DataTypes};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct PendingImpl {
    pub implementor: TypeId,
    pub contract_name: String,
    pub contract_site: Option<Site>,
    pub file: PathBuf,
    pub line: u32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct InterfaceShape {
    /// Whether it has a method signature. `onClick: () => void` is a property.
    pub has_method: bool,
    pub arity: usize,
    /// Whether it describes code that is elsewhere, as in `declare global`.
    pub is_ambient: bool,
}

#[derive(Clone, Debug)]
pub struct ImportBinding {
    pub file: PathBuf,
    pub local_name: String,
    pub specifier: String,
    pub imported_name: String,
    pub direct: bool,
}

#[derive(Default)]
pub struct PendingFacts {
    pub packages: BTreeMap<String, PackageFact>,
    pub types: Vec<TypeFact>,
    pub declarations: Vec<(Site, TypeId)>,
    /// Only transparent type aliases, with the original token on each side.
    pub aliases: Vec<(Site, Site)>,
    pub injections: Vec<InjectionFact>,
    pub injection_sites: Vec<Vec<Option<Site>>>,
    pub imports: Vec<PendingImport>,
    pub implementations: Vec<PendingImpl>,
    pub interfaces: HashMap<TypeId, InterfaceShape>,
    pub bindings: Vec<ImportBinding>,
    pub exports: std::collections::HashSet<(PathBuf, String)>,
    pub data_types: DataTypes,
}

#[derive(Clone)]
pub(crate) struct WalkCtx<'a> {
    pub(crate) package_id: PackageId,
    pub(crate) links: Option<&'a dyn SourceLinks>,
    pub(crate) script: Option<&'a ScriptMap>,
    pub(crate) file: PathBuf,
    pub(crate) name_prefix: String,
    pub(crate) parent_type: Option<TypeId>,
    pub(crate) in_function: bool,
    pub(crate) in_namespace: bool,
    /// In a `.d.ts` file or behind `declare`.
    pub(crate) is_ambient: bool,
}

impl WalkCtx<'_> {
    pub(crate) fn site(&self, bytes: std::ops::Range<usize>) -> Option<Site> {
        self.links?;
        let bytes = match self.script {
            Some(map) => map.original(bytes)?,
            None => bytes,
        };
        Some(Site::new(&self.file, bytes))
    }
}

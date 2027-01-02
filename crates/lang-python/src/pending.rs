use archmonitor_plugin_api::{PackageId, Site, TypeId};
use extract_common::DataTypes;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) imports: Vec<PendingImport>,
    pub(crate) exports: HashMap<PathBuf, std::collections::HashSet<String>>,
    pub(crate) bases: Vec<PendingBase>,
    pub(crate) registrations: Vec<PendingRegistration>,
    pub(crate) aliases: HashMap<PathBuf, HashMap<String, String>>,
    pub(crate) from_imports: HashMap<PathBuf, Vec<ImportedName>>,
    pub(crate) class_meta: HashMap<TypeId, ClassMeta>,
    pub(crate) declarations: Vec<(Site, TypeId)>,
    pub(crate) alias_classes: Vec<(Site, TypeId)>,
    pub(crate) type_aliases: Vec<(Site, Site)>,
    pub(crate) injection_sites: Vec<Vec<Option<Site>>>,
    pub(crate) data_types: DataTypes,
}

/// A module-level from-import with no wildcard or rebinding.
pub(crate) struct ImportedName {
    pub(crate) line: u32,
    pub(crate) module: String,
    pub(crate) original: String,
    pub(crate) binding: String,
}

pub(crate) struct PendingImport {
    pub(crate) from_file: PathBuf,
    pub(crate) sites: Vec<Site>,
    pub(crate) runtime: Option<Importer>,
    pub(crate) from_package: PackageId,
    pub(crate) line: u32,
    pub(crate) module: String,
    pub(crate) names: Vec<(String, Vec<Site>)>,
    pub(crate) relative_level: usize,
    /// Under `if TYPE_CHECKING:`, so the running program skips it.
    pub(crate) type_only: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum Importer {
    Builtin,
    Importlib,
}

pub(crate) struct PendingBase {
    pub(crate) implementor: TypeId,
    pub(crate) file: PathBuf,
    pub(crate) line: u32,
    pub(crate) base: String,
    pub(crate) site: Option<Site>,
}

#[derive(Default)]
pub(crate) struct ClassMeta {
    pub(crate) direct_contract: bool,
    pub(crate) protocol: bool,
    /// Methods without a decorator that makes them properties.
    pub(crate) methods: BTreeSet<String>,
    pub(crate) abstract_names: BTreeSet<String>,
    /// Methods with a body and class attributes.
    pub(crate) defined_names: BTreeSet<String>,
}

/// `Port.register(Adapter)`, or `@Port.register` on a class.
pub(crate) struct PendingRegistration {
    pub(crate) contract: String,
    pub(crate) contract_site: Option<Site>,
    pub(crate) adapter_site: Option<Site>,
    pub(crate) implementor: String,
    pub(crate) file: PathBuf,
    pub(crate) line: u32,
}

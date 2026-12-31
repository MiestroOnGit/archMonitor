use archmonitor_plugin_api::{Site, TypeId};
use extract_common::c_family::PendingInclude;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::PathBuf;

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) includes: Vec<PendingInclude>,
    pub(crate) bases: Vec<PendingBase>,
    pub(crate) constructors: Vec<PendingCtor>,
    pub(crate) class_meta: HashMap<TypeId, ClassMeta>,
    pub(crate) declarations: HashMap<TypeId, Site>,
    /// The alias declaration and the type token it names.
    pub(crate) aliases: Vec<(Site, Site)>,
}

pub(crate) struct PendingBase {
    pub(crate) implementor: TypeId,
    pub(crate) site: Site,
    pub(crate) line: u32,
    pub(crate) base: String,
    pub(crate) only_base: bool,
}

pub(crate) struct PendingCtor {
    pub(crate) owner: Option<Site>,
    pub(crate) class_name: String,
    pub(crate) qualified_class: String,
    pub(crate) file: PathBuf,
    pub(crate) line: u32,
    pub(crate) collaborators: Vec<Parameter>,
    pub(crate) is_definition: bool,
}

pub(crate) struct Parameter {
    pub(crate) plain: bool,
    pub(crate) label: String,
    pub(crate) span: Option<Range<usize>>,
}

#[derive(Default)]
pub(crate) struct ClassMeta {
    /// Also true for a pure virtual destructor, which no subclass has to define.
    pub(crate) has_pure_virtual: bool,
    pub(crate) pure_methods: BTreeSet<String>,
    /// Methods declared without `= 0`. Their bodies are often in another file.
    pub(crate) declared_methods: BTreeSet<String>,
    /// Whether a macro such as `MOCK_METHOD(…)` may declare more methods.
    pub(crate) has_macro_members: bool,
}

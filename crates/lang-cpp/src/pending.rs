use archmonitor_plugin_api::TypeId;
use std::collections::HashMap;
use std::path::PathBuf;

use crate::includes::PendingInclude;

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) includes: Vec<PendingInclude>,
    pub(crate) bases: Vec<PendingBase>,
    pub(crate) constructors: Vec<PendingCtor>,
    pub(crate) class_meta: HashMap<TypeId, ClassMeta>,
}

pub(crate) struct PendingBase {
    pub(crate) implementor: TypeId,
    pub(crate) file: PathBuf,
    pub(crate) line: u32,
    pub(crate) base: String,
}

pub(crate) struct PendingCtor {
    pub(crate) class_name: String,
    pub(crate) qualified_class: String,
    pub(crate) file: PathBuf,
    pub(crate) line: u32,
    pub(crate) collaborators: Vec<String>,
    pub(crate) is_definition: bool,
}

#[derive(Default)]
pub(crate) struct ClassMeta {
    pub(crate) has_pure_virtual: bool,
    pub(crate) has_method_body: bool,
}

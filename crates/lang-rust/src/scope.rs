use archmonitor_plugin_api::TypeId;

#[derive(Clone, Debug)]
pub(crate) struct Scope {
    pub(crate) module: String,
    pub(crate) parent_type: Option<TypeId>,
    pub(crate) parent_qualified: Option<String>,
    pub(crate) nested: bool,
    pub(crate) in_function: bool,
}

impl Scope {
    pub(crate) fn file_root(module: String) -> Self {
        Self {
            module,
            parent_type: None,
            parent_qualified: None,
            nested: false,
            in_function: false,
        }
    }
}

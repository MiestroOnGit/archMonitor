use archmonitor_plugin_api::TypeId;
use std::borrow::Cow;

#[derive(Clone, Debug)]
pub(crate) struct Scope {
    pub(crate) module: String,
    pub(crate) parent_type: Option<TypeId>,
    pub(crate) parent_qualified: Option<String>,
    pub(crate) nested: bool,
    pub(crate) in_function: bool,
    /// Only a test build compiles this code.
    pub(crate) in_test: bool,
}

impl Scope {
    pub(crate) fn file_root(module: String, in_test: bool) -> Self {
        Self {
            module,
            parent_type: None,
            parent_qualified: None,
            nested: false,
            in_function: false,
            in_test,
        }
    }

    /// The scope of a child, which its attributes may limit to tests.
    pub(crate) fn for_child(&self, gated: bool) -> Cow<'_, Self> {
        if !gated || self.in_test {
            return Cow::Borrowed(self);
        }
        let mut inner = self.clone();
        inner.in_test = true;
        Cow::Owned(inner)
    }
}

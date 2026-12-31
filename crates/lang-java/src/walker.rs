use crate::index::TypeIndex;
use archmonitor_plugin_api::{LanguageFacts, TypeFact};
use extract_common::{JvmPeers, TypeLookup};
use std::path::Path;

pub(crate) struct ImplWalker<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) package: &'a str,
    pub(crate) imports: &'a [String],
    pub(crate) types: &'a TypeLookup<'a>,
    pub(crate) index: &'a TypeIndex<'a>,
    pub(crate) kotlin: &'a JvmPeers,
    pub(crate) stack: Vec<TypeFact>,
    pub(crate) facts: &'a mut LanguageFacts,
}

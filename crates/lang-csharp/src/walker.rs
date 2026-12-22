use crate::imports::UsingDirective;
use archmonitor_plugin_api::{LanguageFacts, TypeFact};
use extract_common::TypeLookup;
use std::path::Path;

pub(crate) struct ImplWalker<'a> {
    pub(crate) source: &'a str,
    pub(crate) file: &'a Path,
    pub(crate) package: String,
    pub(crate) usings: &'a [UsingDirective],
    pub(crate) types: &'a TypeLookup<'a>,
    pub(crate) originals: &'a TypeLookup<'a>,
    pub(crate) stack: Vec<TypeFact>,
    pub(crate) facts: &'a mut LanguageFacts,
}

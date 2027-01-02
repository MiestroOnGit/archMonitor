//! Which functions nothing uses, by the source and by SCIP indexes.

mod around;
mod extract;
mod families;
mod judge;

use crate::scip::BoundScip;
use archmonitor_plugin_api::{LanguageFrontend, LanguageId, SourceFile};
use extract::read;
use judge::Judge;
use std::collections::BTreeSet;
use std::path::PathBuf;

/// A function that nothing uses.
#[derive(Clone, Debug)]
pub(crate) struct UnusedFunction {
    pub(crate) file: PathBuf,
    pub(crate) language: LanguageId,
    pub(crate) line: u32,
    /// The full declaration, such as `com.shop.Cart.total(int)`.
    pub(crate) signature: String,
    /// The full names of the functions that a call of it could name: its own and those
    /// that override it.
    pub(crate) names: Vec<String>,
    /// Whether the package of the file belongs before these names.
    pub(crate) needs_package: bool,
    pub(crate) separator: &'static str,
    pub(crate) in_test: bool,
    pub(crate) test_only: bool,
    pub(crate) ambiguous: bool,
}

/// What a check learns about the uses.
#[derive(Debug, Default)]
pub(crate) struct Usage {
    pub(crate) unused: Vec<UnusedFunction>,
    /// The languages whose frontends cannot tell.
    pub(crate) without: BTreeSet<LanguageId>,
}

pub(super) type RecordUse<'a> = &'a dyn Fn(archmonitor_plugin_api::LinkRequest<'_>, bool) -> bool;

/// Find the functions without a use.
pub(crate) fn find_unused(
    files: &[SourceFile],
    tests: &std::collections::HashSet<&std::path::Path>,
    frontends: &[Box<dyn LanguageFrontend>],
    bound: &BoundScip<'_>,
    links: Option<&dyn archmonitor_plugin_api::SourceLinks>,
    record: Option<RecordUse<'_>>,
) -> Usage {
    let (facts, without) = read(
        files,
        frontends,
        links.or_else(|| (!bound.places.is_empty()).then_some(bound)),
    );
    let unused = Judge::new(files, tests, &facts, bound, record).unused();
    Usage { without, unused }
}

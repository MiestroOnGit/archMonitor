//! Resolve JavaScript imports, aliases, and CommonJS requires.

use crate::extract::PendingFacts;
use archmonitor_plugin_api::{ExtractContext, LanguageFacts, LanguageId, SourceLinks};
use extract_common::ecma::resolve_imports;
pub fn resolve_pending(
    cx: &ExtractContext,
    language: &LanguageId,
    pending: PendingFacts,
    facts: &mut LanguageFacts,
    links: Option<&dyn SourceLinks>,
) {
    facts.packages = pending.packages.into_values().collect();
    facts.types = pending.types;
    facts.injections = pending.injections;

    resolve_imports(cx, language, pending.imports, links, facts);
}

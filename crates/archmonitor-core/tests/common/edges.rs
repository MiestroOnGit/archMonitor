use archmonitor_core::ResolvedEdge;
use archmonitor_plugin_api::{LanguageId, PackageId};
use std::path::PathBuf;

pub fn edge(
    language: &LanguageId,
    from: &str,
    from_file: &str,
    to: &str,
    to_file: Option<&str>,
    line: u32,
) -> ResolvedEdge {
    ResolvedEdge {
        from_package: PackageId::new(language, from),
        from_file: PathBuf::from(from_file),
        to_package: PackageId::new(language, to),
        to_file: to_file.map(PathBuf::from),
        line,
        raw_target: to.into(),
        in_test: false,
        type_only: false,
    }
}

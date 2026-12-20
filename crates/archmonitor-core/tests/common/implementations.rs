use archmonitor_plugin_api::{ImplementationFact, LanguageId, TypeId};
use std::path::PathBuf;

pub fn implementation(
    language: &LanguageId,
    implementor_file: &str,
    implementor: &str,
    implementor_line: u32,
    contract_file: &str,
    contract: &str,
    contract_line: u32,
) -> ImplementationFact {
    ImplementationFact {
        implementor: TypeId::new(language, implementor_file, implementor, implementor_line),
        contract: TypeId::new(language, contract_file, contract, contract_line),
        file: PathBuf::from(implementor_file),
        line: implementor_line,
    }
}

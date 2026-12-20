//! Stub language used by the plugin guide. Directories are packages.

use archmonitor_plugin_api::{
    ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, LanguageId, PackageFact,
    PackageId, SourceFile,
};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub struct StubFrontend;

impl LanguageFrontend for StubFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::stub()
    }

    fn file_extensions(&self) -> &[&str] {
        &["stub"]
    }

    fn extract(
        &self,
        _cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        let mut facts = LanguageFacts::new(LanguageId::stub());
        let mut packages: BTreeMap<String, PackageFact> = BTreeMap::new();
        for file in files {
            let dir = file
                .relative_path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            let name = archmonitor_plugin_api::slash_path(&dir);
            let id = PackageId::new(&LanguageId::stub(), &name);
            packages
                .entry(name.clone())
                .or_insert_with(|| PackageFact {
                    id,
                    name,
                    language: LanguageId::stub(),
                    path: dir,
                    parent: None,
                    files: Vec::new(),
                })
                .files
                .push(file.relative_path.clone());
        }
        facts.packages = packages.into_values().collect();
        Ok(facts)
    }
}

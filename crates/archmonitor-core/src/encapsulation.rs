use crate::config::EncapsulationConfig;
use crate::graph::GraphPackage;
use archmonitor_plugin_api::LanguageId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Public,
    Internal,
    FullyPublic,
}

#[derive(Clone, Debug, Default)]
pub struct ResolvedEncapsulation {
    pub modules: crate::scope::Scoped<Vec<crate::config::PublicApi>>,
    pub internal_names: Vec<String>,
    pub public_entries: BTreeMap<String, Vec<String>>,
}

/// A config that sets nothing. The names stay as they are, which is how a nested
/// config without `encapsulation` inherits them. The built-in names are where a
/// policy starts, see [`default_internal_names`].
impl Default for EncapsulationConfig {
    fn default() -> Self {
        Self {
            modules: None,
            internal_names: None,
            public_entries: BTreeMap::new(),
        }
    }
}

pub fn default_internal_names() -> Vec<String> {
    vec!["internal".into(), "impl".into()]
}

/// The internal names for one language. The default ones are lowercase, but C#
/// namespaces start with a capital letter.
pub(crate) fn internal_names_in(language: &LanguageId, names: &[String]) -> Vec<String> {
    let mut names = names.to_vec();
    if *language == LanguageId::csharp() && names == default_internal_names() {
        names.push("Internal".into());
    }
    names
}

pub fn default_public_entries(language: &LanguageId) -> Vec<String> {
    match language.as_str() {
        "typescript" | "javascript" => {
            vec!["index.ts".into(), "index.js".into(), "index.tsx".into()]
        }
        "python" => vec!["__init__.py".into()],
        "java" | "csharp" => Vec::new(),
        "c" | "cpp" => Vec::new(),
        "rust" => vec!["lib.rs".into(), "mod.rs".into(), "main.rs".into()],
        _ => Vec::new(),
    }
}

pub fn known_encapsulation_languages() -> &'static [&'static str] {
    &[
        "java",
        "csharp",
        "typescript",
        "javascript",
        "python",
        "c",
        "cpp",
        "rust",
        "go",
        "kotlin",
        "stub",
    ]
}

/// Classify a package as public or internal from resolved encapsulation config.
/// Frontends emit paths and module names only.
pub fn classify_visibility(
    package: &GraphPackage,
    encapsulation: &ResolvedEncapsulation,
) -> Visibility {
    let names = internal_names_in(&package.language, &encapsulation.internal_names);
    if package_matches_internal_name(package, &names) {
        return Visibility::Internal;
    }
    let entries = public_entries_for(package.language.as_str(), encapsulation);
    if entries.is_empty() || !package_matches_public_entry(package, &entries) {
        // A package with no declared or default entry point is fully public.
        return Visibility::FullyPublic;
    }
    Visibility::Public
}

fn public_entries_for(language: &str, encapsulation: &ResolvedEncapsulation) -> Vec<String> {
    if let Some(entries) = encapsulation.public_entries.get(language) {
        return entries.clone();
    }
    default_public_entries(&LanguageId::new(language))
}

fn package_matches_internal_name(package: &GraphPackage, internal_names: &[String]) -> bool {
    if internal_names.is_empty() {
        return false;
    }
    if path_has_internal_segment(&package.path, internal_names) {
        return true;
    }
    if name_is_internal(&package.name, internal_names) {
        return true;
    }
    if file_stem_is_internal(&package.path, internal_names) {
        return true;
    }
    package.files.iter().any(|file| {
        path_has_internal_segment(file, internal_names)
            || file_stem_is_internal(file, internal_names)
    })
}

fn package_matches_public_entry(package: &GraphPackage, entries: &[String]) -> bool {
    if file_name_in(&package.path, entries) {
        return true;
    }
    package.files.iter().any(|file| file_name_in(file, entries))
}

fn path_has_internal_segment(path: &Path, internal_names: &[String]) -> bool {
    path.components().any(|component| {
        component
            .as_os_str()
            .to_str()
            .map(|segment| {
                name_is_internal(segment, internal_names)
                    || file_stem_is_internal(Path::new(segment), internal_names)
            })
            .unwrap_or(false)
    })
}

fn name_is_internal(name: &str, internal_names: &[String]) -> bool {
    if internal_names.iter().any(|internal| internal == name) {
        return true;
    }
    name.split(['.', '/', ':'])
        .filter(|segment| !segment.is_empty())
        .any(|segment| internal_names.iter().any(|internal| internal == segment))
}

fn file_stem_is_internal(path: &Path, internal_names: &[String]) -> bool {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| internal_names.iter().any(|internal| internal == stem))
        .unwrap_or(false)
}

fn file_name_in(path: &Path, entries: &[String]) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| entries.iter().any(|entry| entry == name))
        .unwrap_or(false)
}

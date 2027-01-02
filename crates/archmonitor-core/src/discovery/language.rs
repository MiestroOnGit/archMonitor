//! Which language reads a file.

use archmonitor_plugin_api::{LanguageFrontend, LanguageId};
use std::path::Path;

fn language_for_extension<'a>(
    extension: &str,
    frontends: &'a [&dyn LanguageFrontend],
) -> Option<(LanguageId, &'a dyn LanguageFrontend)> {
    let extension = extension.trim_start_matches('.');
    if let Some(language) = language_id_for_extension(extension, false) {
        if let Some(frontend) = frontends
            .iter()
            .copied()
            .find(|frontend| frontend.id().as_str() == language)
        {
            return Some((LanguageId::new(language), frontend));
        }
    }
    for frontend in frontends {
        if frontend
            .file_extensions()
            .iter()
            .any(|ext| ext.trim_start_matches('.') == extension)
        {
            return Some((frontend.id(), *frontend));
        }
    }
    None
}

pub(super) fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
}

/// Whether a frontend reads files with the extension of `path`.
pub(super) fn is_source(path: &Path, frontends: &[&dyn LanguageFrontend]) -> bool {
    extension_of(path).is_some_and(|ext| assign_language(&ext, false, frontends).is_some())
}

pub(super) fn is_cpp_source_ext(ext: &str) -> bool {
    matches!(
        ext,
        "cc" | "cpp" | "cxx" | "cppm" | "ixx" | "hpp" | "hh" | "hxx"
    )
}

fn language_id_for_extension(ext: &str, cpp_present: bool) -> Option<&'static str> {
    Some(match ext {
        "java" => "java",
        "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "c" => "c",
        "cc" | "cpp" | "cxx" | "cppm" | "ixx" | "hpp" | "hh" | "hxx" => "cpp",
        "rs" => "rust",
        "cs" => "csharp",
        "go" => "go",
        "kt" => "kotlin",
        "stub" => "stub",
        "h" => {
            if cpp_present {
                "cpp"
            } else {
                "c"
            }
        }
        _ => return None,
    })
}

pub(super) fn assign_language(
    ext: &str,
    cpp_present: bool,
    frontends: &[&dyn LanguageFrontend],
) -> Option<LanguageId> {
    if let Some(id) = language_id_for_extension(ext, cpp_present) {
        if frontends
            .iter()
            .any(|frontend| frontend.id().as_str() == id)
        {
            return Some(LanguageId::new(id));
        }
        if ext == "h" {
            let fallback = if id == "cpp" { "c" } else { "cpp" };
            if frontends
                .iter()
                .any(|frontend| frontend.id().as_str() == fallback)
            {
                return Some(LanguageId::new(fallback));
            }
        }
        return None;
    }
    language_for_extension(ext, frontends).map(|(id, _)| id)
}

pub(super) fn manifests(
    candidates: &[super::Candidate],
    frontends: &[&dyn LanguageFrontend],
    config: &super::LoadedConfig,
) -> Result<Vec<archmonitor_plugin_api::SourceFile>, super::ConfigError> {
    let all = !config.raw.build_rules.is_empty();
    if !all && !config.turns_on("namespace_matches_folders") {
        return Ok(vec![]);
    }
    let mut files = Vec::new();
    for file in candidates {
        if file.is_link
            || !frontends
                .iter()
                .any(|it| (all || it.id().as_str() == "csharp") && it.is_manifest(&file.relative))
        {
            continue;
        }
        let contents =
            std::fs::read_to_string(&file.path).map_err(|source| super::ConfigError::Io {
                path: file.path.clone(),
                source,
            })?;
        files.push(archmonitor_plugin_api::SourceFile {
            path: file.path.clone(),
            relative_path: archmonitor_plugin_api::slash_path(&file.relative).into(),
            language: LanguageId::new("manifest"),
            contents,
        });
    }
    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(files)
}

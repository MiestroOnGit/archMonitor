mod nested;

use crate::config::{ConfigError, LoadedConfig, NestedConfig};
use archmonitor_plugin_api::{slash_path, LanguageFrontend, LanguageId, SourceFile};
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use nested::{config_directories, load_nested_configs, shows_config};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct DiscoveryResult {
    pub files: Vec<SourceFile>,
    pub skipped: Vec<PathBuf>,
    /// Configs below the project root, parents first.
    pub nested: Vec<NestedConfig>,
}

/// A file that the walk found.
struct Candidate {
    path: PathBuf,
    /// Relative to the project root.
    relative: PathBuf,
    extension: String,
    is_link: bool,
}

/// Walk roots, find nested configs, apply excludes, and assign each file to one
/// language by extension.
pub fn discover_files(
    project_root: &Path,
    config: &LoadedConfig,
    frontends: &[&dyn LanguageFrontend],
) -> Result<DiscoveryResult, ConfigError> {
    let globs = compile_globs(config)?;
    let roots = discovery_roots(project_root, config)?;

    let (mut candidates, mut skipped) = find_candidates(project_root, config, &roots, &globs);
    let shows_config = |directory: &Path| {
        let directory = project_root.join(directory);
        let walker = walk_root(
            project_root,
            &directory,
            &globs,
            config.raw.respect_gitignore,
        );
        shows_config(walker, project_root, &directory)
    };
    let directories = config_directories(project_root, &roots, &candidates, shows_config);
    let nested = load_nested_configs(
        project_root,
        config,
        globs,
        directories,
        &mut candidates,
        &mut skipped,
    )?;
    drop_links_to_found_files(&mut candidates);

    let files = read_files(candidates, frontends)?;
    skipped.sort();
    skipped.dedup();
    Ok(DiscoveryResult {
        files,
        skipped,
        nested,
    })
}

/// Walk the roots. The second list holds the excluded files.
fn find_candidates(
    project_root: &Path,
    config: &LoadedConfig,
    roots: &[PathBuf],
    globs: &GlobSet,
) -> (Vec<Candidate>, Vec<PathBuf>) {
    let mut candidates: Vec<Candidate> = Vec::new();
    let mut skipped = Vec::new();
    // Roots can overlap, as `src` and `src/api` do.
    let mut seen = HashSet::new();

    for root in roots {
        let walker = walk_root(project_root, root, globs, config.raw.respect_gitignore);
        for entry in walker.build() {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            let is_link = entry.path_is_symlink();
            // Bazel lays out the sources of a rule as links to files.
            let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
            if !is_file && !(is_link && entry.path().is_file()) {
                continue;
            }
            let abs = entry.path().to_path_buf();
            let rel = relative_to(project_root, &abs);
            if !seen.insert(rel.clone()) {
                continue;
            }
            if path_excluded(&rel, globs) {
                skipped.push(rel);
                continue;
            }
            let Some(ext) = extension_of(&abs) else {
                continue;
            };
            candidates.push(Candidate {
                path: abs,
                relative: rel,
                extension: ext,
                is_link,
            });
        }
    }
    (candidates, skipped)
}

/// Assign each file to a language and read it.
fn read_files(
    candidates: Vec<Candidate>,
    frontends: &[&dyn LanguageFrontend],
) -> Result<Vec<SourceFile>, ConfigError> {
    let cpp_present = candidates
        .iter()
        .any(|file| is_cpp_source_ext(&file.extension));
    let mut files = Vec::new();
    for candidate in candidates {
        let Some(language) = assign_language(&candidate.extension, cpp_present, frontends) else {
            continue;
        };
        let bytes = fs::read(&candidate.path).map_err(|source| ConfigError::Io {
            path: candidate.path.clone(),
            source,
        })?;
        files.push(SourceFile {
            relative_path: PathBuf::from(slash_path(&candidate.relative)),
            path: candidate.path,
            language,
            contents: String::from_utf8_lossy(&bytes).into_owned(),
        });
    }

    files.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));
    Ok(files)
}

/// A link beside the file it points to would check that file twice.
fn drop_links_to_found_files(candidates: &mut Vec<Candidate>) {
    if !candidates.iter().any(|file| file.is_link) {
        return;
    }
    let found: HashSet<PathBuf> = candidates
        .iter()
        .filter(|file| !file.is_link)
        .filter_map(|file| fs::canonicalize(&file.path).ok())
        .collect();
    candidates.retain(|file| {
        let target = fs::canonicalize(&file.path);
        !file.is_link || target.is_ok_and(|target| !found.contains(&target))
    });
}

pub fn language_for_extension<'a>(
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

/// Walk one root. Only `.gitignore` files take part, not a user's global ignore
/// file, so every machine checks the same files.
fn walk_root(project_root: &Path, root: &Path, globs: &GlobSet, gitignore: bool) -> WalkBuilder {
    let globs = globs.clone();
    // Like Git, look above the project only up to the root of the repository.
    // Without one, start at the project root to see its own `.gitignore`.
    let in_repository = is_in_repository(root);
    let below_project = lexically_normal(root).starts_with(lexically_normal(project_root));
    let start = if in_repository || !below_project {
        root
    } else {
        project_root
    };
    let (project_root, root) = (project_root.to_path_buf(), root.to_path_buf());
    let mut walker = WalkBuilder::new(start);
    walker
        .standard_filters(false)
        .git_ignore(gitignore)
        .parents(gitignore && in_repository)
        .require_git(in_repository)
        .filter_entry(move |entry| {
            let path = entry.path();
            if root.starts_with(path) {
                return true;
            }
            let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
            path.starts_with(&root)
                && !(is_git_dir(path)
                    || is_dir && path_excluded(&relative_to(&project_root, path), &globs))
        });
    walker
}

fn is_in_repository(path: &Path) -> bool {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let path = lexically_normal(&path);
    path.ancestors().any(|dir| dir.join(".git").exists())
}

/// `path` without its `..` parts. A root such as `app/../shared` only looks as if
/// it lay below `app`.
fn lexically_normal(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        let below_a_name = matches!(normal.components().next_back(), Some(Component::Normal(_)));
        match part {
            Component::CurDir => {}
            Component::ParentDir if below_a_name => {
                normal.pop();
            }
            part => normal.push(part),
        }
    }
    normal
}

/// Resolve configured roots. A root that is missing would leave its files
/// unchecked, so it is an error rather than an empty walk.
fn discovery_roots(
    project_root: &Path,
    config: &LoadedConfig,
) -> Result<Vec<PathBuf>, ConfigError> {
    if config.raw.roots.is_empty() {
        return Ok(vec![project_root.to_path_buf()]);
    }
    config
        .raw
        .roots
        .iter()
        .map(|root| existing_root(project_root, config, root))
        .collect()
}

fn existing_root(
    project_root: &Path,
    config: &LoadedConfig,
    root: &str,
) -> Result<PathBuf, ConfigError> {
    // `join` keeps an absolute root as it is.
    let path = project_root.join(root);
    if path.exists() {
        Ok(path)
    } else {
        Err(ConfigError::MissingRoot {
            path: config.path.clone(),
            root: root.to_string(),
        })
    }
}

fn compile_globs(config: &LoadedConfig) -> Result<GlobSet, ConfigError> {
    let mut builder = GlobSetBuilder::new();
    for pattern in &config.exclude_patterns {
        for expanded in expand_exclude_pattern(pattern) {
            let glob = Glob::new(&expanded).map_err(|err| ConfigError::Parse {
                path: config.path.clone(),
                message: format!("invalid glob '{expanded}': {err}"),
            })?;
            builder.add(glob);
        }
    }
    builder.build().map_err(|err| ConfigError::Parse {
        path: config.path.clone(),
        message: format!("invalid exclude globs: {err}"),
    })
}

fn expand_exclude_pattern(pattern: &str) -> Vec<String> {
    let normalized = pattern.replace('\\', "/");
    let mut out = vec![normalized.clone()];
    if let Some(stripped) = normalized.strip_suffix("/**") {
        out.push(stripped.to_string());
        out.push(format!("{stripped}/**"));
    }
    if !normalized.contains('*') && !normalized.contains('?') && !normalized.contains('[') {
        out.push(format!("{normalized}/**"));
        out.push(format!("**/{normalized}"));
        out.push(format!("**/{normalized}/**"));
    }
    out
}

fn path_excluded(relative: &Path, globs: &GlobSet) -> bool {
    let slash = slash_path(relative);
    if slash.is_empty() {
        return false;
    }
    if globs.is_match(&slash) {
        return true;
    }
    let mut current = PathBuf::new();
    for component in relative.components() {
        current.push(component);
        if globs.is_match(slash_path(&current)) {
            return true;
        }
    }
    false
}

fn relative_to(project_root: &Path, path: &Path) -> PathBuf {
    path.strip_prefix(project_root)
        .unwrap_or(path)
        .to_path_buf()
}

fn is_git_dir(path: &Path) -> bool {
    path.file_name().and_then(|name| name.to_str()) == Some(".git")
}

fn extension_of(path: &Path) -> Option<String> {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
}

fn is_cpp_source_ext(ext: &str) -> bool {
    matches!(ext, "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx")
}

fn language_id_for_extension(ext: &str, cpp_present: bool) -> Option<&'static str> {
    Some(match ext {
        "java" => "java",
        "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte" => "typescript",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "py" => "python",
        "c" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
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

fn assign_language(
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

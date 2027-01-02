mod covers;
mod git_pattern;
mod gitignore;
mod language;
mod nested;
mod walk;

use crate::config::{default_exclude_patterns, ConfigError, FilesIn, LoadedConfig, NestedConfig};
use archmonitor_plugin_api::{slash_path, LanguageFrontend, SourceFile};
pub(crate) use covers::covers;
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::DirEntry;
use language::{assign_language, extension_of, is_cpp_source_ext, is_source};
use nested::{config_directories, load_nested_configs, shows_config};
use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use walk::{unreadable_note, walk_root, walk_start, Pruned};

#[derive(Clone, Debug, Default)]
pub struct DiscoveryResult {
    pub files: Vec<SourceFile>,
    pub manifests: Vec<SourceFile>,
    pub excluded: Excluded,
    /// A note for each directory that could not be read.
    pub unreadable: Vec<String>,
    /// Configs below the project root, parents first.
    pub nested: Vec<NestedConfig>,
}

/// What `exclude` kept out of the check. The paths are relative to the project
/// root and sorted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Excluded {
    /// The directories that the walk did not enter. What they hold is not known.
    pub directories: Vec<PathBuf>,
    /// The source files that the walk found and an exclude names.
    pub files: Vec<PathBuf>,
    /// How many of the directories the built-in excludes name. A config with its
    /// own `exclude` has none.
    pub default_directories: usize,
    /// How many of the files the built-in excludes name.
    pub default_files: usize,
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
    let configs = ConfigSource {
        root: project_root,
        config,
        places: &|directory| {
            vec![Place {
                directory: directory.to_path_buf(),
                files: FilesIn::All,
            }]
        },
    };
    discover_with_configs_of(&configs, project_root, config, true, frontends)
}

/// Where the nested configs come from. The version of a config can be another one than
/// that of the code which it judges.
pub(crate) struct ConfigSource<'a> {
    pub(crate) root: &'a Path,
    /// The root config as it names the places there.
    pub(crate) config: &'a LoadedConfig,
    /// The directories in the code that a config in this directory applies to.
    pub(crate) places: &'a dyn Fn(&Path) -> Vec<Place>,
}

/// What a nested config applies to.
pub(crate) struct Place {
    pub(crate) directory: PathBuf,
    pub(crate) files: FilesIn,
}

/// Find the files below `project_root`, and the nested configs of `configs`. A source
/// root that is missing is an error if the code `has_all_roots`.
pub(crate) fn discover_with_configs_of(
    configs: &ConfigSource,
    project_root: &Path,
    config: &LoadedConfig,
    has_all_roots: bool,
    frontends: &[&dyn LanguageFrontend],
) -> Result<DiscoveryResult, ConfigError> {
    let globs = compile_globs(config)?;
    let config_root = configs.root;
    let is_same_version = config_root == project_root;
    let roots = if has_all_roots {
        discovery_roots(project_root, config)?
    } else {
        existing_roots(project_root, config)
    };
    let sieve = Sieve {
        project_root,
        globs: &globs,
        defaults: default_globs(config)?,
        frontends,
    };

    let Found {
        mut candidates,
        mut excluded,
        unreadable,
        ..
    } = find_candidates(&sieve, config, &roots);
    let config_globs = compile_globs(configs.config)?;
    let directories = if is_same_version {
        nested_directories(&sieve, config, &roots, &candidates)
    } else {
        let sieve = Sieve {
            project_root: config_root,
            globs: &config_globs,
            defaults: GlobSet::empty(),
            frontends,
        };
        let roots = existing_roots(config_root, configs.config);
        let found = find_candidates(&sieve, configs.config, &roots);
        nested_directories(&sieve, configs.config, &roots, &found.candidates)
    };
    let nested = load_nested_configs(
        configs,
        config_globs,
        directories,
        &mut candidates,
        &mut excluded.files,
    )?;
    drop_links_to_found_files(&mut candidates);

    let manifests = if config.raw.build_rules.is_empty() {
        vec![]
    } else {
        language::manifests(&candidates, frontends)?
    };
    let files = read_files(candidates, frontends)?;
    // A nested config can exclude a file that no frontend reads.
    excluded.files.retain(|path| is_source(path, frontends));
    // The report prints these paths, so they get `/` on Windows as well.
    for paths in [&mut excluded.directories, &mut excluded.files] {
        paths
            .iter_mut()
            .for_each(|path| *path = PathBuf::from(slash_path(path)));
        paths.sort();
        paths.dedup();
    }
    Ok(DiscoveryResult {
        manifests,
        files,
        excluded,
        unreadable,
        nested,
    })
}

/// The directories that hold a nested config.
fn nested_directories(
    sieve: &Sieve,
    config: &LoadedConfig,
    roots: &[PathBuf],
    candidates: &[Candidate],
) -> BTreeSet<PathBuf> {
    let shows_config = |directory: &Path| {
        let directory = sieve.project_root.join(directory);
        // This walk looks above the roots, so what it leaves out is not reported.
        let unreported = Pruned::default();
        let gitignore = config.raw.respect_gitignore;
        let walker = walk_root(
            sieve.project_root,
            &directory,
            sieve.globs,
            gitignore,
            &unreported,
        );
        shows_config(walker, sieve.project_root, &directory)
    };
    config_directories(sieve.project_root, roots, candidates, shows_config)
}

/// What decides whether the walk keeps a file.
struct Sieve<'a> {
    project_root: &'a Path,
    /// The excludes of the root config.
    globs: &'a GlobSet,
    /// The built-in excludes, if the root config leaves the choice to them.
    defaults: GlobSet,
    frontends: &'a [&'a dyn LanguageFrontend],
}

impl Sieve<'_> {
    /// Whether the built-in excludes are what keeps `path` out.
    fn is_default(&self, path: &Path) -> bool {
        path_excluded(path, &self.defaults)
    }
}

/// What the walk of the roots found.
#[derive(Default)]
struct Found {
    candidates: Vec<Candidate>,
    excluded: Excluded,
    unreadable: Vec<String>,
    /// Roots can overlap, as `src` and `src/api` do.
    seen: HashSet<PathBuf>,
}

impl Found {
    fn add(&mut self, sieve: &Sieve, entry: &DirEntry) {
        let is_link = entry.path_is_symlink();
        // Bazel lays out the sources of a rule as links to files.
        let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
        if !is_file && !(is_link && entry.path().is_file()) {
            return;
        }
        let abs = entry.path().to_path_buf();
        let rel = relative_to(sieve.project_root, &abs);
        if !self.seen.insert(rel.clone()) {
            return;
        }
        if path_excluded(&rel, sieve.globs) {
            // The report counts the files that an exclude hides from the rules.
            if is_source(&rel, sieve.frontends) {
                self.excluded.default_files += usize::from(sieve.is_default(&rel));
                self.excluded.files.push(rel);
            }
            return;
        }
        let Some(ext) = extension_of(&abs) else {
            return;
        };
        self.candidates.push(Candidate {
            path: abs,
            relative: rel,
            extension: ext,
            is_link,
        });
    }
}

/// Walk the roots. The walk stays out of the excluded directories.
fn find_candidates(sieve: &Sieve, config: &LoadedConfig, roots: &[PathBuf]) -> Found {
    let mut found = Found::default();
    let pruned = Pruned::default();
    let gitignore = config.raw.respect_gitignore;
    for root in roots {
        let walker = walk_root(sieve.project_root, root, sieve.globs, gitignore, &pruned);
        for entry in walker.build() {
            match entry {
                Ok(entry) => found.add(sieve, &entry),
                Err(error) => found
                    .unreadable
                    .push(unreadable_note(sieve.project_root, &error)),
            }
        }
    }
    // Overlapping roots meet the same directory twice.
    found.unreadable.sort();
    found.unreadable.dedup();
    found.excluded.directories = pruned.take();
    let by_default = |directory: &&PathBuf| sieve.is_default(directory);
    found.excluded.default_directories =
        found.excluded.directories.iter().filter(by_default).count();
    found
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

/// The roots that this version of the code has. Another version may have added or
/// removed one.
fn existing_roots(project_root: &Path, config: &LoadedConfig) -> Vec<PathBuf> {
    if config.raw.roots.is_empty() {
        return vec![project_root.to_path_buf()];
    }
    let roots = config.raw.roots.iter().map(|root| project_root.join(root));
    roots.filter(|root| root.exists()).collect()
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

/// The built-in excludes. They are empty for a config that sets `exclude`: what
/// such a config hides is its own choice.
fn default_globs(config: &LoadedConfig) -> Result<GlobSet, ConfigError> {
    match config.raw.exclude {
        Some(_) => Ok(GlobSet::empty()),
        None => compile_patterns(config, &default_exclude_patterns()),
    }
}

impl LoadedConfig {
    /// Whether `exclude` leaves out a whole directory.
    pub fn excludes(&self, directory: &Path) -> Result<bool, ConfigError> {
        Ok(path_excluded(directory, &compile_globs(self)?))
    }
}

pub(crate) fn compile_globs(config: &LoadedConfig) -> Result<GlobSet, ConfigError> {
    compile_patterns(config, &config.exclude_patterns)
}

fn compile_patterns(config: &LoadedConfig, patterns: &[String]) -> Result<GlobSet, ConfigError> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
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

pub(crate) fn path_excluded(relative: &Path, globs: &GlobSet) -> bool {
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

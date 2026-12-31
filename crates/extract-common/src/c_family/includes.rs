use crate::c_family::commands::{lexical_normalize, CompileCommands};
use crate::c_family::system_headers::is_system_header;
use crate::node_text;
use archmonitor_plugin_api::{
    slash_path, EdgeFact, ExtractContext, LanguageFacts, LanguageId, PackageId, Site, SourceFile,
    SourceLinks, UnresolvedDependency,
};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use tree_sitter::Node;

#[derive(Clone, Debug)]
pub struct PendingInclude {
    pub from_file: PathBuf,
    pub from_package: PackageId,
    pub line: u32,
    pub raw: String,
    pub angled: bool,
    literal: Option<Range<usize>>,
}

impl PendingInclude {
    pub fn new(file: &SourceFile, package: &PackageId, line: u32, path: Node<'_>) -> Self {
        let text = node_text(path, &file.contents);
        let parsed = parse_include_path(text);
        let literal = parsed.as_ref().map(|_| path.byte_range());
        let (raw, angled) = parsed.unwrap_or_else(|| (text.to_string(), false));
        Self {
            from_file: file.relative_path.clone(),
            from_package: package.clone(),
            line,
            raw,
            angled,
            literal,
        }
    }

    fn indexed_header(&self, index: &FileIndex, links: &dyn SourceLinks) -> Option<PathBuf> {
        if self.raw.is_empty() || (self.angled && is_system_header(&self.raw)) {
            return None;
        }
        // scip-clang spans the quotes or brackets too. A macro has no literal here.
        let site = Site::new(&self.from_file, self.literal.clone()?);
        let target = if index.has_candidates(&self.raw) {
            links.project_module(&site)?
        } else {
            links.module_file(&site)?
        };
        let language = index.language_of(&target).map(LanguageId::as_str);
        if target != self.from_file && matches!(language, Some("c" | "cpp")) {
            Some(target)
        } else {
            links.rejected(&site);
            None
        }
    }
}

pub fn parse_include_path(text: &str) -> Option<(String, bool)> {
    let trimmed = text.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        return Some((trimmed[1..trimmed.len() - 1].to_string(), false));
    }
    if trimmed.starts_with('<') && trimmed.ends_with('>') && trimmed.len() >= 2 {
        return Some((trimmed[1..trimmed.len() - 1].to_string(), true));
    }
    None
}

pub fn resolve_includes(
    language: &LanguageId,
    cx: &ExtractContext,
    files: &[SourceFile],
    includes: &[PendingInclude],
    links: Option<&dyn SourceLinks>,
    facts: &mut LanguageFacts,
) {
    let index = FileIndex::build(cx, files);
    let commands = CompileCommands::load(cx);
    for include in includes {
        record_include_resolution(language, &index, commands.as_ref(), include, links, facts);
    }
}

fn record_include_resolution(
    language: &LanguageId,
    index: &FileIndex,
    commands: Option<&CompileCommands>,
    include: &PendingInclude,
    links: Option<&dyn SourceLinks>,
    facts: &mut LanguageFacts,
) {
    let target = resolve_one(index, commands, include, links);
    match target {
        Some(target) => {
            // Headers go to C++ when the project has any, and package ids name the
            // language, so an edge must point at the language of the target file.
            let language = index.language_of(&target).unwrap_or(language);
            record_resolved_include(language, include, target, facts);
        }
        None => facts.unresolved.push(UnresolvedDependency {
            from_package: Some(include.from_package.clone()),
            from_file: include.from_file.clone(),
            line: include.line,
            target: include.raw.clone(),
            external: include.angled,
            in_test: false,
        }),
    }
}

fn record_resolved_include(
    language: &LanguageId,
    include: &PendingInclude,
    target: PathBuf,
    facts: &mut LanguageFacts,
) {
    if target == include.from_file {
        return;
    }
    facts.edges.push(EdgeFact {
        from_package: include.from_package.clone(),
        from_file: include.from_file.clone(),
        to_package: PackageId::new(language, &package_name_for_file(&target)),
        to_file: Some(target),
        line: include.line,
        raw_target: include.raw.clone(),
        in_test: false,
        type_only: false,
    });
}

fn resolve_one(
    index: &FileIndex,
    commands: Option<&CompileCommands>,
    include: &PendingInclude,
    links: Option<&dyn SourceLinks>,
) -> Option<PathBuf> {
    if include.raw.is_empty() {
        return None;
    }
    if !include.angled {
        if let Some(found) = index.relative_to_file(&include.from_file, &include.raw) {
            return Some(found);
        }
    }
    let (fallback, exact) = commands
        .map(|commands| resolve_with_commands(index, commands, include))
        .unwrap_or_default();
    if exact || (include.angled && is_system_header(&include.raw)) {
        return fallback;
    }
    links
        .and_then(|links| include.indexed_header(index, links))
        .or(fallback)
        .or_else(|| {
            commands
                .is_none()
                .then(|| index.suffix_match(&include.raw))
                .flatten()
        })
}

/// Only unanimous commands for this file establish the include path.
/// Preserve the prior source guess for headers or conflicting variants.
fn resolve_with_commands(
    index: &FileIndex,
    commands: &CompileCommands,
    include: &PendingInclude,
) -> (Option<PathBuf>, bool) {
    let find = |dirs: &[PathBuf]| {
        dirs.iter()
            .find_map(|dir| index.under_dir(dir, &include.raw))
    };
    let Some((last, previous)) = commands
        .commands_for(&include.from_file)
        .and_then(|dirs| dirs.split_last())
    else {
        return (find(commands.all_dirs()), false);
    };
    let chosen = find(last);
    let exact = chosen.is_some() && previous.iter().all(|dirs| find(dirs) == chosen);
    (chosen, exact)
}

struct FileIndex {
    languages: HashMap<PathBuf, LanguageId>,
    by_relative: HashMap<String, PathBuf>,
    by_file_name: HashMap<String, Vec<PathBuf>>,
    project_root: PathBuf,
}

impl FileIndex {
    fn build(cx: &ExtractContext, files: &[SourceFile]) -> Self {
        let mut by_relative = HashMap::new();
        let mut by_file_name = HashMap::new();
        let mut seen = HashSet::new();
        let mut languages = HashMap::new();
        for file in cx.files.iter().chain(files.iter()) {
            remember_file(file, &mut by_relative, &mut by_file_name, &mut seen);
            languages.insert(file.relative_path.clone(), file.language.clone());
        }
        Self {
            languages,
            by_relative,
            by_file_name,
            project_root: cx.project_root.clone(),
        }
    }

    fn language_of(&self, path: &Path) -> Option<&LanguageId> {
        self.languages.get(path)
    }

    fn relative_to_file(&self, from_file: &Path, include: &str) -> Option<PathBuf> {
        let dir = from_file.parent().unwrap_or_else(|| Path::new(""));
        let joined = lexical_normalize(&dir.join(include));
        self.lookup_relative(&joined)
    }

    fn under_dir(&self, dir: &Path, include: &str) -> Option<PathBuf> {
        let joined = lexical_normalize(&dir.join(include));
        if let Some(found) = self.lookup_relative(&joined) {
            return Some(found);
        }
        relative_under_root(&self.project_root, &joined)
            .and_then(|relative| self.lookup_relative(&relative))
    }

    fn lookup_relative(&self, path: &Path) -> Option<PathBuf> {
        let key = slash_path(path);
        self.by_relative
            .get(&key)
            .cloned()
            .or_else(|| self.by_relative.get(key.trim_start_matches("./")).cloned())
    }

    fn has_candidates(&self, include: &str) -> bool {
        self.by_file_name
            .get(file_name(include))
            .is_some_and(|files| files.iter().any(|file| path_matches_suffix(file, include)))
    }

    fn suffix_match(&self, include: &str) -> Option<PathBuf> {
        let needle = include.replace('\\', "/");
        let matches: Vec<PathBuf> = self
            .by_file_name
            .get(file_name(&needle))?
            .iter()
            .filter(|path| path_matches_suffix(path, &needle))
            .cloned()
            .collect();
        unique_match(matches)
    }
}

fn remember_file(
    file: &SourceFile,
    by_relative: &mut HashMap<String, PathBuf>,
    by_file_name: &mut HashMap<String, Vec<PathBuf>>,
    seen: &mut HashSet<String>,
) {
    let key = slash_path(&file.relative_path);
    if seen.insert(key.clone()) {
        by_file_name
            .entry(file_name(&key).to_string())
            .or_default()
            .push(file.relative_path.clone());
        by_relative.insert(key, file.relative_path.clone());
    }
}

fn relative_under_root(project_root: &Path, joined: &Path) -> Option<PathBuf> {
    let root = lexical_normalize(project_root);
    joined.strip_prefix(&root).ok().map(Path::to_path_buf)
}

/// What follows the last slash. `Path::file_name` would skip a trailing `..` or
/// slash, and such an include must not match any file.
fn file_name(slash_path: &str) -> &str {
    slash_path.rsplit('/').next().unwrap_or(slash_path)
}

fn path_matches_suffix(path: &Path, needle: &str) -> bool {
    slash_path(path)
        .strip_suffix(needle)
        .is_some_and(|before| before.is_empty() || before.ends_with('/'))
}

fn unique_match(matches: Vec<PathBuf>) -> Option<PathBuf> {
    if matches.len() == 1 {
        Some(matches[0].clone())
    } else {
        None
    }
}

pub fn package_name_for_file(relative: &Path) -> String {
    let dir = relative.parent().unwrap_or_else(|| Path::new(""));
    if dir.as_os_str().is_empty() {
        ".".to_string()
    } else {
        slash_path(dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Header;

    impl SourceLinks for Header {
        fn definition(&self, _: &Site) -> Option<Site> {
            None
        }
        fn module_file(&self, _: &Site) -> Option<PathBuf> {
            Some("two/target.h".into())
        }
        fn implementation_targets(&self, _: &Site) -> Vec<Site> {
            vec![]
        }
    }

    #[test]
    fn an_indexed_literal_displaces_a_guess_but_keeps_an_exact_command() {
        let files = ["one/target.h", "two/target.h"].map(|name| SourceFile {
            path: Path::new("/repo").join(name),
            relative_path: name.into(),
            language: LanguageId::cpp(),
            contents: String::new(),
        });
        let cx = ExtractContext {
            project_root: "/repo".into(),
            roots: vec![],
            files: files.to_vec(),
            with_tests: false,
        };
        let index = FileIndex::build(&cx, &files);
        let include = PendingInclude {
            from_file: "src/main.c".into(),
            from_package: PackageId::new(&LanguageId::c(), "src"),
            line: 1,
            raw: "target.h".into(),
            angled: false,
            literal: Some(9..19),
        };
        let find = |file: &str, a: &str, b: &str| {
            let entries = [a, b].map(|dir| json!({"file":file,"arguments":["cc","-I",dir]}));
            let commands = CompileCommands::from_entries(&cx, &entries);
            resolve_one(&index, Some(&commands), &include, Some(&Header)).unwrap()
        };
        assert_eq!(find("src/main.c", "one", "one"), Path::new("one/target.h"));
        assert_eq!(find("src/main.c", "two", "one"), Path::new("two/target.h"));
        assert_eq!(find("src/main.c", "one", "two"), Path::new("two/target.h"));
        assert_eq!(find("src/else.c", "one", "two"), Path::new("two/target.h"));
    }
}

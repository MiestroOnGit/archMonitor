//! Reachability follows file loads. A Rust use can name a file that no
//! module declaration ever loaded, so only mod and include! load files.
mod possible;

use crate::config::{LoadedConfig, Severity};
use crate::graph::ArchGraph;
use crate::policy::PolicyIndex;
use crate::report::Finding;
use crate::rules::support::{finding, glob_matches_any, language_path_rule};
use crate::rules::{test_files, Rule};
use crate::scope::relative_to;
use archmonitor_plugin_api::slash_path;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub(crate) struct NoUnreachableFiles;

const ID: &str = "no_unreachable_files";

type Files<'a> = BTreeMap<&'a Path, &'a str>;
type Imports<'a> = BTreeMap<&'a Path, Vec<&'a Path>>;
type Roots = (PathBuf, Vec<String>);

fn production<'a>(graph: &'a ArchGraph, policies: &PolicyIndex) -> Files<'a> {
    let tests = test_files(graph, policies);
    graph
        .files
        .iter()
        .filter_map(|file| {
            let path = file.path.as_path();
            let name = path.file_name()?.to_str()?;
            let language = file.language.as_str();
            let kind = match language {
                "javascript" | "typescript" => "ecma",
                "c" | "cpp" => "c-family",
                "python" | "rust" => language,
                _ => return None,
            };
            let declaration = [".d.ts", ".d.cts", ".d.mts"]
                .iter()
                .any(|suffix| name.ends_with(suffix));
            let config = name.contains(".config.") || matches!(name, "setup.py" | "conftest.py");
            (!declaration && !config && !tests.contains(path)).then_some((path, kind))
        })
        .collect()
}

fn groups<'a>(
    graph: &'a ArchGraph,
    policies: &PolicyIndex,
    files: &Files<'_>,
) -> BTreeMap<Roots, Vec<(&'a Path, Severity)>> {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    let top = policies.for_everything();
    if let Some(rule) = top
        .rule(ID)
        .filter(|rule| rule.enabled && rule.severity != Severity::Off)
    {
        let entries = rule.params.entry_files.clone();
        groups
            .entry((entries.directory, entries.value))
            .or_default();
    }
    for file in &graph.files {
        if !files.contains_key(file.path.as_path()) {
            continue;
        }
        let Some(rule) = language_path_rule(policies, &file.language, &file.path, ID) else {
            continue;
        };
        let entries = rule.params.entry_files;
        groups
            .entry((entries.directory, entries.value))
            .or_default()
            .push((file.path.as_path(), rule.severity));
    }
    groups
}

fn matches(entries: &Roots, glob: &String, file: &Path) -> bool {
    let name = slash_path(&relative_to(&entries.0, file));
    glob_matches_any(std::slice::from_ref(glob), &[&name])
}

pub(crate) fn check_entry_files(
    graph: &ArchGraph,
    config: &LoadedConfig,
    notes: &mut Vec<String>,
) -> Result<(), String> {
    let policies = PolicyIndex::new(config.clone());
    let files = production(graph, &policies);
    for entries in groups(graph, &policies, &files).keys() {
        if entries.1.is_empty() {
            return Err(format!(
                "{ID}.entry_files needs at least one production file glob"
            ));
        }
        for glob in &entries.1 {
            if !files.keys().any(|path| matches(entries, glob, path)) {
                return Err(format!(
                    "{ID}.entry_files glob {glob:?} matches no production file"
                ));
            }
        }
    }
    for item in graph.unresolved.iter().filter(|item| {
        !item.in_test && !item.external && files.contains_key(item.from_file.as_path())
    }) {
        if possible::candidates(item, &files).next().is_some() {
            notes.push(format!(
                "{}:{} {ID} skips possible targets of unresolved {} and their dependencies",
                slash_path(&item.from_file),
                item.line,
                item.target
            ));
        }
    }
    Ok(())
}

impl Rule for NoUnreachableFiles {
    fn id(&self) -> &'static str {
        ID
    }

    fn evaluate(&self, graph: &ArchGraph, policies: &PolicyIndex) -> Vec<Finding> {
        if !policies.config().turns_on(ID) {
            return Vec::new();
        }
        let files = production(graph, policies);
        let imports = imports(graph, &files);
        let mut findings = Vec::new();
        for (entries, subjects) in groups(graph, policies, &files) {
            let roots: Vec<_> = files
                .keys()
                .copied()
                .filter(|path| entries.1.iter().any(|glob| matches(&entries, glob, path)))
                .collect();
            let kinds: BTreeSet<_> = roots.iter().map(|path| files[path]).collect();
            let reached = reachable(&imports, roots);
            let unseen = subjects
                .into_iter()
                .filter(|(path, _)| kinds.contains(files[path]) && !reached.contains(path));
            for (path, severity) in unseen {
                findings.push(finding(
                    ID,
                    severity,
                    format!("no entry file reaches {}", slash_path(path)),
                    Some(path.into()),
                    Some(1),
                    None,
                    None,
                ));
            }
        }
        findings
    }
}

fn imports<'a>(graph: &'a ArchGraph, files: &Files<'a>) -> Imports<'a> {
    let mut imports = Imports::new();
    for (file, target) in &graph.possible_loads {
        if files.contains_key(file.as_path()) && files.contains_key(target.as_path()) {
            imports.entry(file).or_default().push(target);
        }
    }
    for edge in graph.edges.iter().filter(|edge| !edge.in_test) {
        let Some(&kind) = files.get(edge.from_file.as_path()) else {
            continue;
        };
        if kind == "rust"
            && !edge.raw_target.starts_with("mod ")
            && !edge.raw_target.starts_with("include!")
        {
            continue;
        }
        if let Some(target) = edge
            .to_file
            .as_deref()
            .filter(|path| files.contains_key(path))
        {
            imports.entry(&edge.from_file).or_default().push(target);
        }
    }
    for (&file, _) in files.iter().filter(|(_, kind)| **kind == "python") {
        for dir in file.ancestors().skip(1) {
            if let Some((&init, _)) = files.get_key_value(dir.join("__init__.py").as_path()) {
                imports.entry(file).or_default().push(init);
            }
        }
    }
    for item in graph
        .unresolved
        .iter()
        .filter(|item| !item.in_test && !item.external)
    {
        let possible = possible::candidates(item, files);
        imports.entry(&item.from_file).or_default().extend(possible);
    }
    imports
}

fn reachable<'a>(imports: &Imports<'a>, mut queue: Vec<&'a Path>) -> BTreeSet<&'a Path> {
    let mut reached = BTreeSet::new();
    while let Some(path) = queue.pop() {
        if reached.insert(path) {
            queue.extend(imports.get(path).into_iter().flatten().copied());
        }
    }
    reached
}

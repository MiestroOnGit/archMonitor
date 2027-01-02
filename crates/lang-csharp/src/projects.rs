//! Read checked .csproj files without starting MSBuild or following imports.
mod xml;
use archmonitor_plugin_api::{
    manifest_path, slash_path, BuildModule, BuildReference, Condition, LanguageId, SourceFile,
};
use globset::{GlobBuilder, GlobMatcher};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use xml::{Item, Project};

pub(super) fn read(
    manifest: &SourceFile,
    files: &[SourceFile],
    notes: &mut Vec<String>,
) -> Option<BuildModule> {
    let path = &manifest.relative_path;
    let project = match Project::parse(&manifest.contents) {
        Ok(parsed) => parsed,
        Err(error) => {
            notes.push(format!(
                "{}: cannot read project XML: {error}",
                path.display()
            ));
            return None;
        }
    };
    let name = path.file_stem()?.to_str()?.to_string();
    let root_namespace =
        (!project.namespace_uncertain).then(|| project.namespace.unwrap_or_else(|| name.clone()));
    let mut module = BuildModule {
        name,
        manifest: path.clone(),
        owners: vec![],
        references: vec![],
        root_namespace,
        owner_conditions: BTreeMap::new(),
    };
    let sources: Vec<_> = files
        .iter()
        .filter(|f| f.language == LanguageId::csharp())
        .map(|f| &f.relative_path)
        .collect();
    let mut owners = BTreeMap::new();
    if project.default_compile.unwrap_or(project.sdk) {
        let dir = path.parent()?;
        for source in &sources {
            if included(dir, source) {
                owners.insert((*source).clone(), Condition::always(true));
            }
        }
    }
    for item in project.items {
        let result = match item.kind.as_str() {
            "compile" => compile(path, item, &sources, &mut owners),
            _ => reference(&mut module, item),
        };
        if let Err(error) = result {
            notes.push(format!("{}: {error}", path.display()));
        }
    }
    for (path, condition) in owners {
        if !always(&condition) {
            module.owner_conditions.insert(path.clone(), condition);
        }
        module.owners.push(path);
    }
    Some(module)
}

fn included(dir: &Path, file: &Path) -> bool {
    file.strip_prefix(dir)
        .is_ok_and(|suffix| !suffix.iter().any(|name| name == "bin" || name == "obj"))
}

fn always(term: &Condition) -> bool {
    matches!(term,Condition::All(parts) if parts.iter().all(always))
}

fn patterns(path: &Path, item: &Item, key: &str) -> Result<Vec<GlobMatcher>, String> {
    let mut patterns = Vec::new();
    let Some(specs) = item.properties.get(key) else {
        return Ok(patterns);
    };
    for raw in specs.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let unsupported = || format!("line {} has an unsupported {key} path {raw}", item.line);
        if raw.contains(['$', '@', '%']) {
            return Err(unsupported());
        }
        let target = manifest_path(path, raw).ok_or_else(unsupported)?;
        let glob = GlobBuilder::new(&slash_path(&target))
            .literal_separator(true)
            .build()
            .map_err(|_| unsupported())?;
        patterns.push(glob.compile_matcher());
    }
    Ok(patterns)
}

fn compile(
    path: &Path,
    item: Item,
    sources: &[&PathBuf],
    owners: &mut BTreeMap<PathBuf, Condition>,
) -> Result<(), String> {
    let include = patterns(path, &item, "include")?;
    let exclude = patterns(path, &item, "exclude")?;
    let remove = patterns(path, &item, "remove")?;
    for source in sources {
        let matches = |globs: &[GlobMatcher]| globs.iter().any(|g| g.is_match(source));
        if matches(&remove) {
            let Some(prior) = owners.remove(*source) else {
                continue;
            };
            if !always(&item.condition) {
                owners.insert(
                    (*source).clone(),
                    Condition::All(vec![prior, item.condition.clone().inverted()]),
                );
            }
        } else if matches(&include) && !matches(&exclude) {
            let mut test = item.condition.clone();
            if let Some(prior) = owners.remove(*source) {
                test = Condition::Any(vec![prior, test]);
            }
            owners.insert((*source).clone(), test);
        }
    }
    Ok(())
}

fn reference(module: &mut BuildModule, item: Item) -> Result<(), String> {
    let remove = patterns(&module.manifest, &item, "remove")?;
    for edge in &mut module.references {
        if edge
            .target
            .as_ref()
            .is_some_and(|p| remove.iter().any(|g| g.is_match(p)))
        {
            edge.condition = Condition::All(vec![
                edge.condition.clone(),
                item.condition.clone().inverted(),
            ]);
        }
    }
    let Some(specs) = item.properties.get("include") else {
        return Ok(());
    };
    let excluded = patterns(&module.manifest, &item, "exclude")?;
    for raw in specs.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let unsupported = || {
            format!(
                "line {} has an unsupported project reference {raw}",
                item.line
            )
        };
        if raw.contains(['$', '@', '%', '*', '?']) {
            return Err(unsupported());
        }
        let path = manifest_path(&module.manifest, raw).ok_or_else(unsupported)?;
        if excluded.iter().any(|g| g.is_match(&path)) {
            continue;
        }
        let name = path
            .file_stem()
            .ok_or_else(unsupported)?
            .to_string_lossy()
            .into_owned();
        module.references.push(BuildReference {
            kind: "ProjectReference".into(),
            line: item.line,
            name,
            target: Some(path),
            condition: item.condition.clone(),
        });
    }
    Ok(())
}

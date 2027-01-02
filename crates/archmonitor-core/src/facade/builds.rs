//! Project the affected language family before resolving imports. Edits mask
//! UTF-8 bytes in place so locations still address the original source and SCIP.
use super::{evidence::Extraction, CheckFacade, FacadeError, SourceFile};
use crate::config::BuildConfiguration;
use crate::graph::{
    configurations::{
        assignments::{Assignment, Options},
        Projection,
    },
    merge_with_links, ArchGraph,
};
use archmonitor_plugin_api::{BuildRegion, ExtractContext, LanguageFacts, LanguageId, SourceLinks};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

type Regions = BTreeMap<PathBuf, Vec<BuildRegion>>;

pub(super) fn family(id: &LanguageId) -> LanguageId {
    if id.as_str() == "cpp" {
        LanguageId::c()
    } else {
        id.clone()
    }
}

pub(super) struct Conditional<'a> {
    pub(super) context: &'a ExtractContext,
    pub(super) plan: &'a Extraction<'a>,
    pub(super) links: Option<&'a dyn SourceLinks>,
    pub(super) named: &'a BTreeMap<String, BuildConfiguration>,
}

impl CheckFacade {
    pub(super) fn conditions(&self, cx: &ExtractContext) -> BTreeMap<LanguageId, Regions> {
        let mut groups = BTreeMap::<LanguageId, Regions>::new();
        for file in &cx.files {
            let Some(frontend) = self.frontends.iter().find(|it| it.id() == file.language) else {
                continue;
            };
            let regions = frontend.build_regions(file);
            if !regions.is_empty() {
                groups
                    .entry(family(&file.language))
                    .or_default()
                    .insert(file.relative_path.clone(), regions);
            }
        }
        groups
    }

    pub(super) fn project_builds(
        &self,
        input: Conditional<'_>,
        graph: &mut ArchGraph,
        facts: Vec<LanguageFacts>,
        groups: BTreeMap<LanguageId, Regions>,
    ) -> Result<(), FacadeError> {
        if groups.is_empty() {
            return Ok(());
        }
        let remaining: Vec<_> = facts
            .into_iter()
            .filter(|f| !groups.contains_key(&family(&f.language)))
            .collect();
        if !remaining.is_empty() {
            let mut fixed = merge_with_links(&remaining, input.links);
            fixed.files = graph
                .files
                .iter()
                .filter(|f| !groups.contains_key(&family(&f.language)))
                .cloned()
                .collect();
            graph.projections.push(Projection {
                names: vec![],
                graph: fixed,
            });
        }
        for (id, regions) in groups {
            let mut options = Options::default();
            for region in regions.values().flatten() {
                options.collect(&region.condition);
            }
            let all = options.builds(input.named, &mut graph.build_notes);
            let files: Vec<_> = input
                .context
                .files
                .iter()
                .filter(|f| family(&f.language) == id)
                .collect();
            for (name, assignment) in all {
                let before = graph.build_notes.len();
                let active =
                    active_files(&files, &regions, &assignment, &mut graph.build_notes, &name);
                let mut projected = self.project(&input, active, &id, graph, &regions)?;
                let uncertain = graph.build_notes.len() != before;
                possible_loads(
                    &mut projected,
                    graph,
                    &files,
                    &regions,
                    &assignment,
                    uncertain,
                );
                let names = (!name.is_empty()).then_some(name).into_iter().collect();
                graph.projections.push(Projection {
                    names,
                    graph: projected,
                });
            }
        }
        graph.build_notes.sort();
        graph.build_notes.dedup();
        graph.union_imports();
        Ok(())
    }

    fn project(
        &self,
        input: &Conditional<'_>,
        mut files: Vec<SourceFile>,
        id: &LanguageId,
        graph: &ArchGraph,
        regions: &Regions,
    ) -> Result<ArchGraph, FacadeError> {
        if *id == LanguageId::rust() {
            if let Some(frontend) = self.frontends.iter().find(|it| it.id() == *id) {
                remove_inactive_modules(&mut files, graph, regions, frontend.as_ref());
            }
        }
        let context = ExtractContext {
            files,
            project_root: input.context.project_root.clone(),
            roots: input.context.roots.clone(),
            with_tests: false,
        };
        let mut facts = Vec::new();
        for frontend in &self.frontends {
            let files: Vec<_> = context
                .files_for_language(&frontend.id())
                .into_iter()
                .cloned()
                .collect();
            if !files.is_empty() {
                facts.push(
                    input
                        .plan
                        .read(frontend.as_ref(), &context, &files, input.links)?,
                );
            }
        }
        let mut projected = merge_with_links(&facts, input.links);
        projected.functions.clear();
        projected.tests.clear();
        let active: BTreeSet<_> = context
            .files
            .iter()
            .map(|file| &file.relative_path)
            .collect();
        projected.files = graph
            .files
            .iter()
            .filter(|file| active.contains(&file.path))
            .cloned()
            .collect();
        Ok(projected)
    }
}

fn active_files(
    files: &[&SourceFile],
    regions: &Regions,
    assignment: &Assignment,
    notes: &mut Vec<String>,
    name: &str,
) -> Vec<SourceFile> {
    files
        .iter()
        .filter_map(|file| {
            let mut copy = (*file).clone();
            let Some(mask) = regions.get(&file.relative_path) else {
                return Some(copy);
            };
            let mut bytes = copy.contents.into_bytes();
            for region in mask {
                match assignment.matches(&region.condition) {
                    Ok(true) => continue,
                    Err(reason) => {
                        let line = file.contents[..region.range.start].lines().count().max(1);
                        notes.push(format!(
                            "uncertain build {name} at {}:{line}: {reason}",
                            file.relative_path.display()
                        ));
                    }
                    _ => (),
                }
                if region.range == (0..bytes.len()) {
                    return None;
                }
                let masked = bytes[region.range.clone()].iter_mut();
                masked
                    .filter(|ch| !matches!(**ch, b'\n' | b'\r'))
                    .for_each(|ch| *ch = b' ');
            }
            copy.contents = String::from_utf8(bytes).expect("regions cover whole tokens");
            Some(copy)
        })
        .collect()
}

/// The Rust frontend infers modules for otherwise unowned files. A disabled
/// declaration must not bring its child and the child's imports back that way.
fn remove_inactive_modules(
    files: &mut Vec<SourceFile>,
    graph: &ArchGraph,
    regions: &Regions,
    frontend: &dyn super::LanguageFrontend,
) {
    let mut parents: BTreeMap<&Path, Vec<_>> = BTreeMap::new();
    for edge in &graph.edges {
        if !edge.raw_target.starts_with("mod ") && !edge.raw_target.starts_with("include!") {
            continue;
        }
        if let Some(file) = edge.to_file.as_deref().filter(|p| *p != edge.from_file) {
            parents.entry(file).or_default().push(edge);
        }
    }
    let mut active: BTreeSet<&Path> = BTreeSet::new();
    let mut loads = BTreeMap::new();
    for file in files.iter() {
        let path = file.relative_path.as_path();
        if regions.contains_key(path) {
            loads.insert(path, frontend.module_loads(file));
        }
        if !parents.contains_key(path) {
            active.insert(path);
        }
    }
    let loaded = |edge: &crate::graph::ResolvedEdge| {
        loads.get(edge.from_file.as_path()).is_none_or(|items| {
            items
                .iter()
                .any(|(line, raw)| *line == edge.line && raw == &edge.raw_target)
        })
    };
    loop {
        let count = active.len();
        for (child, edges) in &parents {
            let live = edges
                .iter()
                .any(|edge| active.contains(edge.from_file.as_path()) && loaded(edge));
            if live {
                active.insert(child);
            }
        }
        if active.len() == count {
            break;
        }
    }
    let active: BTreeSet<PathBuf> = active.into_iter().map(Path::to_path_buf).collect();
    files.retain(|f| active.contains(&f.relative_path));
}

pub(super) fn extract_roots(project_root: &Path, config: &super::LoadedConfig) -> Vec<PathBuf> {
    if config.raw.roots.is_empty() {
        vec![project_root.to_path_buf()]
    } else {
        config
            .raw
            .roots
            .iter()
            .map(|root| {
                let path = PathBuf::from(root);
                if path.is_absolute() {
                    path
                } else {
                    project_root.join(path)
                }
            })
            .collect()
    }
}

/// A missing import cannot prove a file unreachable when its guard is unknown.
fn possible_loads(
    view: &mut ArchGraph,
    union: &ArchGraph,
    files: &[&SourceFile],
    regions: &Regions,
    assignment: &Assignment,
    uncertain: bool,
) {
    if !uncertain {
        return;
    }

    let uncertain: BTreeSet<_> = files
        .iter()
        .filter_map(|file| {
            let mask = regions.get(&file.relative_path)?;
            mask.iter()
                .any(|region| assignment.matches(&region.condition).is_err())
                .then_some(&file.relative_path)
        })
        .collect();
    view.possible_loads
        .extend(union.edges.iter().filter_map(|edge| {
            if edge.in_test || !uncertain.contains(&edge.from_file) {
                return None;
            }
            Some((edge.from_file.clone(), edge.to_file.clone()?))
        }));
}

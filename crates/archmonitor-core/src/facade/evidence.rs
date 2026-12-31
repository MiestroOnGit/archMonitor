//! Select indexes once per comparison and bind them to each set of discovered files.

use super::code::Code;
use super::links::{Decisions, Traced};
use super::{CheckFacade, CheckOptions, FacadeError, Pipeline, Purpose};
use crate::config::{LoadedConfig, ScipMode, ScipNeeds};
use crate::graph::find_unused;
use crate::scip::{BoundScip, Scip, ScipCoverage, ScipError};
use archmonitor_plugin_api::{slash_path, SourceFile, SourceLinks};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

impl CheckFacade {
    pub(super) fn pipeline(
        &self,
        code: &Code,
        options: &CheckOptions,
        config: LoadedConfig,
        files: Vec<SourceFile>,
        purpose: Purpose,
    ) -> Result<Pipeline, FacadeError> {
        let mut notes = Vec::new();
        let needs = requested(&config, purpose, code, self.strict_links)?;
        let pair = self.paired(code, &config, &files, purpose);
        let paired = pair.is_some();
        let scip = match pair {
            Some(scip) => scip,
            None if purpose == Purpose::Settings => Rc::default(),
            None => load(&config, code, options, needs, &mut notes)?,
        };
        let same = |file: &SourceFile| paired || is_same_in_other_version(code, file);
        let root = if paired { code.root } else { code.named_root };
        let mut bound = BoundScip::bind(&scip, root, &files, same);
        if needs.required && purpose != Purpose::Settings {
            require_coverage(code, &bound, &files)?;
        }
        bound.skip_unpaired();
        describe(&bound, code, &mut notes);
        let shared = paired || self.shared_inputs(code, &config, &files, &mut bound);
        let plan = Extraction {
            code,
            config: &config,
            purpose,
            needs,
            shared,
            paired,
        };
        let graph = self.indexed_graph(plan, &files, &mut bound, &mut notes)?;
        if matches!(purpose, Purpose::Snapshot | Purpose::Query) {
            for note in &notes {
                (self.note)(note);
            }
        }
        Ok(Pipeline {
            files,
            graph,
            config,
            notes,
            excluded: Default::default(),
        })
    }

    fn indexed_graph(
        &self,
        plan: Extraction<'_>,
        files: &[SourceFile],
        bound: &mut BoundScip<'_>,
        notes: &mut Vec<String>,
    ) -> Result<crate::ArchGraph, FacadeError> {
        let Extraction {
            code,
            config,
            purpose,
            needs,
            shared,
            paired,
        } = plan;
        let trace = self.tracing(config);
        if !shared {
            bound.places.clear();
        }
        let decisions = Decisions::default();
        let traced = Traced {
            bound,
            decisions: &decisions,
            paired,
        };
        let resolver: &dyn SourceLinks = if trace { &traced } else { bound };
        let links = ((shared || trace) && needs.graph).then_some(resolver);
        let testing = purpose == Purpose::Change && needs_tests(config, purpose);
        let mut graph = self.extract(
            code.root,
            config,
            files,
            needs_tests(config, purpose),
            links,
            (testing && (paired || trace)).then_some(resolver),
        )?;
        if trace {
            let side = plan.side();
            let counts = decisions.report(files, config, self.strict_links, side)?;
            if self.verbose_links {
                notes.extend(counts);
            }
        }

        if needs.usage {
            self.add_usage(files, &mut graph, bound, shared, notes);
        }
        Ok(graph)
    }

    pub fn with_comparison_indexes(mut self, indexes: crate::ComparisonIndexes) -> Self {
        self.indexes = Some(indexes);
        self
    }

    pub fn with_link_checks(mut self, strict: bool, verbose: bool) -> Self {
        self.strict_links = strict;
        self.verbose_links = verbose;
        self
    }

    fn tracing(&self, config: &LoadedConfig) -> bool {
        let enabled = config
            .raw
            .scip
            .as_ref()
            .is_none_or(|c| c.mode != ScipMode::Off);
        enabled && (self.verbose_links || self.strict_links)
    }

    pub fn requires_links(&self) -> bool {
        self.strict_links
    }

    fn paired(
        &self,
        code: &Code,
        config: &LoadedConfig,
        files: &[SourceFile],
        purpose: Purpose,
    ) -> Option<Rc<Scip>> {
        if purpose != Purpose::Change
            || code.compared_with?.0 == code.root
            || config
                .raw
                .scip
                .as_ref()
                .is_some_and(|s| s.mode == ScipMode::Off || !s.indexes.is_empty())
        {
            return None;
        }
        self.indexes
            .as_ref()?
            .select(code.root == code.named_root, files)
    }

    fn add_usage(
        &self,
        files: &[SourceFile],
        graph: &mut crate::ArchGraph,
        bound: &mut BoundScip<'_>,
        shared: bool,
        notes: &mut Vec<String>,
    ) {
        if !shared || !bound.allow_types {
            bound.places.clear();
        }
        bound.retain_current_uses();
        let usage = find_unused(files, &self.frontends, bound);
        graph.unused_functions = usage.unused;
        notes.extend(usage.without.iter().map(|language| {
            format!("no_unused_code skips {language}, because its plugin reports no uses")
        }));
    }

    /// Module links connect a literal directly to a file. Type names can pass
    /// through any number of re-exports, which SCIP need not describe.
    fn shared_inputs(
        &self,
        code: &Code,
        config: &LoadedConfig,
        files: &[SourceFile],
        bound: &mut BoundScip<'_>,
    ) -> bool {
        if bound.places.is_empty() {
            return false;
        }
        let Some((other, _)) = code.compared_with else {
            return true;
        };
        if other == code.root {
            return false;
        }
        let frontends: Vec<_> = self.frontends.iter().map(|f| f.as_ref()).collect();
        let Ok(discovery) = crate::discover_files(other, config, &frontends) else {
            return false;
        };
        if !crate::scip::same_build_inputs(code.root, other, files, &discovery.files) {
            return false;
        }
        bound.compare_with(&discovery.files);
        true
    }
}

fn load(
    config: &LoadedConfig,
    code: &Code,
    options: &CheckOptions,
    needs: ScipNeeds,
    notes: &mut Vec<String>,
) -> Result<Rc<Scip>, FacadeError> {
    let mode = config.raw.scip.as_ref().map(|s| s.mode).unwrap_or_default();
    let (mut paths, missing) = indexes(config, code, options, mode);
    if !needs.graph && !needs.usage && !needs.required {
        if !paths.is_empty() {
            notes.push("no enabled rule reads SCIP indexes".into());
        }
        return Ok(Rc::default());
    }
    if let Some(index) = missing.first().filter(|_| needs.required) {
        return Err(FacadeError::Message(format!(
            "required SCIP index {index} does not exist"
        )));
    }
    notes.extend(
        missing.iter().map(|index| {
            format!("the SCIP index {index} does not exist, using source where needed")
        }),
    );
    if paths.is_empty() {
        return Ok(Rc::default());
    }
    let cache = code.compared_with.map(|(_, cache)| cache);
    if let Some(saved) = cache.and_then(|cache| cache.borrow().get(&paths).cloned()) {
        return Ok(saved);
    }
    let index = Rc::new(read_indexes(&mut paths, options, needs.required, notes)?);
    if let Some(cache) = cache {
        cache.borrow_mut().insert(paths, index.clone());
    }
    Ok(index)
}

fn describe(bound: &BoundScip<'_>, code: &Code, notes: &mut Vec<String>) {
    if bound.indexed() == 0 && !bound.scip.roots.is_empty() && code.compared_with.is_none() {
        notes.push("the SCIP indexes are about no file of this project".into());
    }
    if let Some(first) = bound.stale.first() {
        notes.push(format!(
            "the SCIP indexes do not fit {} of {} files, such as {}; write them again after a change",
            bound.stale.len(),
            bound.indexed(),
            slash_path(first)
        ));
    }
}

/// As with a missing build artifact, ignore a damaged optional index. Always
/// report errors for files the caller explicitly supplied on the command line.
fn read_indexes(
    paths: &mut Vec<PathBuf>,
    options: &CheckOptions,
    required: bool,
    notes: &mut Vec<String>,
) -> Result<Scip, ScipError> {
    loop {
        let error = match Scip::read(paths) {
            Ok(scip) => return Ok(scip),
            Err(error) => error,
        };
        let path = match &error {
            ScipError::Read { path, .. } | ScipError::Format { path } => path,
        };
        if required || options.scip_indexes.contains(path) {
            return Err(error);
        }
        notes.push(format!("ignoring optional SCIP index: {error}"));
        paths.retain(|p| p != path);
    }
}

/// In a comparison, validate the index against the checkout that produced it.
/// Only unchanged files can then use its symbols on both sides.
fn require_coverage(
    code: &Code,
    bound: &BoundScip<'_>,
    files: &[SourceFile],
) -> Result<(), FacadeError> {
    let coverage = match code.compared_with {
        Some(_) => ScipCoverage::of(bound.scip, code.named_root, files),
        None => bound.coverage(),
    };
    if let Some(first) = coverage.stale.first() {
        return Err(FacadeError::Message(format!(
            "required SCIP index is stale for {}",
            slash_path(first)
        )));
    }
    if coverage.covered.is_empty() {
        return Err(FacadeError::Message(
            "required SCIP indexes cover no source files. Run `archmonitor index` or supply --scip"
                .into(),
        ));
    }
    if let Some(file) = files
        .iter()
        .find(|f| !coverage.covered.contains(&f.relative_path))
    {
        return Err(FacadeError::Message(format!(
            "required SCIP indexes cover {} of {} files, missing {}",
            coverage.covered.len(),
            files.len(),
            slash_path(&file.relative_path)
        )));
    }
    Ok(())
}

/// The indexes to read, and those that the config names and that are not there.
fn indexes(
    config: &LoadedConfig,
    code: &Code,
    options: &CheckOptions,
    mode: ScipMode,
) -> (Vec<PathBuf>, Vec<String>) {
    if mode == ScipMode::Off {
        return (Vec::new(), Vec::new());
    }
    let config = config.raw.scip.as_ref();
    let named = config.map(|scip| scip.indexes.as_slice());
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for index in named.unwrap_or_default() {
        // A build writes them beside the current code, also for a check of an older version.
        let path = code.named_root.join(index);
        if path.is_file() {
            found.push(path);
        } else {
            missing.push(index.clone());
        }
    }
    found.extend(options.scip_indexes.iter().cloned());
    (found, missing)
}

/// An index knows one version of the code. In a file that the change edits, it would decide
/// in one version and not in the other, and the difference would look like a new finding.
fn is_same_in_other_version(code: &Code, file: &SourceFile) -> bool {
    code.compared_with.is_none_or(|(other, _)| {
        let other = fs::read(other.join(&file.relative_path));
        other.is_ok_and(|contents| contents == file.contents.as_bytes())
    })
}

struct Extraction<'a> {
    code: &'a Code<'a>,
    config: &'a LoadedConfig,
    purpose: Purpose,
    needs: ScipNeeds,
    shared: bool,
    paired: bool,
}

impl Extraction<'_> {
    fn side(&self) -> &'static str {
        if self.code.root == self.code.named_root {
            "current"
        } else {
            "base"
        }
    }
}

fn requested(
    config: &LoadedConfig,
    purpose: Purpose,
    code: &Code,
    strict: bool,
) -> Result<ScipNeeds, FacadeError> {
    let query = matches!(purpose, Purpose::Snapshot | Purpose::Query);
    let mut needs = config.scip_needs();
    needs.graph |= query;
    needs.usage &= !query && purpose != Purpose::Settings;
    if strict
        && config
            .raw
            .scip
            .as_ref()
            .is_some_and(|c| c.mode == ScipMode::Off)
        && code.root == code.named_root
        && !code.is_changed
    {
        return Err(FacadeError::Message(
            "--require-scip-links conflicts with scip.mode off".into(),
        ));
    }
    needs.required |= strict;
    needs.required &= code.root == code.named_root && !code.is_changed;
    Ok(needs)
}

fn needs_tests(config: &LoadedConfig, purpose: Purpose) -> bool {
    purpose == Purpose::Snapshot
        || (purpose == Purpose::Change && config.turns_on("weakened_tests"))
}

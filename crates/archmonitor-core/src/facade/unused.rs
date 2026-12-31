//! Look for functions without a use, with the help of SCIP indexes.

use super::code::Code;
use super::{CheckFacade, CheckOptions, FacadeError, Pipeline};
use crate::config::ScipMode;
use crate::graph::find_unused;
use crate::scip::{BoundScip, Scip, ScipCoverage, ScipError};
use archmonitor_plugin_api::{slash_path, SourceFile};
use std::fs;
use std::path::PathBuf;

const RULE: &str = "no_unused_code";

impl CheckFacade {
    /// Add the functions that nothing uses to the graph, if the rule about them is on. The
    /// graph must be of the whole project, because any file may have the only use.
    pub(super) fn add_unused_functions(
        &self,
        pipeline: &mut Pipeline,
        code: &Code,
        options: &CheckOptions,
    ) -> Result<(), FacadeError> {
        let mode = pipeline
            .config
            .raw
            .scip
            .as_ref()
            .map(|s| s.mode)
            .unwrap_or_default();
        let required =
            mode == ScipMode::Required && code.root == code.named_root && !code.is_changed;
        let (mut indexes, missing) = indexes(pipeline, code, options, mode);
        let enabled = pipeline.config.turns_on(RULE);
        if !enabled && !required {
            if !indexes.is_empty() {
                let note = format!("only {RULE} reads SCIP indexes, and it is off");
                pipeline.notes.push(note);
            }
            return Ok(());
        }
        if let Some(index) = missing.first().filter(|_| required) {
            return Err(FacadeError::Message(format!(
                "required SCIP index {index} does not exist"
            )));
        }
        pipeline.notes.extend(missing.iter().map(|index| {
            format!("the SCIP index {index} does not exist, so {RULE} goes without it")
        }));
        let scip = read_indexes(&mut indexes, options, required, &mut pipeline.notes)?;
        if required {
            require_coverage(&scip, pipeline, code)?;
        }
        if !enabled {
            pipeline
                .notes
                .push(format!("checked SCIP coverage, but {RULE} is off"));
            return Ok(());
        }
        let is_same = |file: &SourceFile| is_same_in_other_version(code, file);
        let bound = BoundScip::bind(&scip, code.named_root, &pipeline.files, is_same);
        let usage = find_unused(&pipeline.files, &self.frontends, &bound);
        pipeline.graph.unused_functions = usage.unused;

        let notes = &mut pipeline.notes;
        notes.extend(usage.without.iter().map(|language| {
            format!("{RULE} skips {language}, because its plugin reports no uses")
        }));
        if bound.indexed() == 0 && !indexes.is_empty() && code.compared_with.is_none() {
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
        Ok(())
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
fn require_coverage(scip: &Scip, pipeline: &Pipeline, code: &Code) -> Result<(), FacadeError> {
    let files = &pipeline.files;
    let coverage = ScipCoverage::of(scip, code.named_root, files);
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
    pipeline: &Pipeline,
    code: &Code,
    options: &CheckOptions,
    mode: ScipMode,
) -> (Vec<PathBuf>, Vec<String>) {
    if mode == ScipMode::Off {
        return (Vec::new(), Vec::new());
    }
    let config = pipeline.config.raw.scip.as_ref();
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
    code.compared_with.is_none_or(|other| {
        let other = fs::read(other.join(&file.relative_path));
        other.is_ok_and(|contents| contents == file.contents.as_bytes())
    })
}

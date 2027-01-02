//! Select indexes once per comparison and bind them to each set of discovered files.

mod load;
use super::code::Code;
use super::links::{Decisions, Traced};
use super::{CheckFacade, CheckOptions, FacadeError, Pipeline, Purpose};
use crate::config::{LoadedConfig, ScipMode, ScipNeeds};
use crate::graph::find_unused;
use crate::scip::{BoundScip, Scip};
use archmonitor_plugin_api::{SourceFile, SourceLinks};
use load::{describe, load, require_coverage};
use std::fs;

use std::rc::Rc;

impl CheckFacade {
    pub(super) fn pipeline(
        &self,
        code: &Code,
        options: &CheckOptions,
        config: LoadedConfig,
        files: Vec<SourceFile>,
        purpose: Purpose,
        attempt: Option<&super::view::Attempt>,
    ) -> Result<Pipeline, FacadeError> {
        let mut notes = Vec::new();
        let needs = requested(&config, purpose, code, self.strict_links)?;
        let pair = attempt.map(|a| a.index.clone());
        let synthetic = code
            .compared_with
            .is_some_and(|(other, _)| other == code.root);
        let paired = pair.is_some();
        let scip = match pair {
            Some(scip) => scip,
            None if synthetic || purpose == Purpose::Settings => Rc::default(),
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
            attempt,
            synthetic,
        };
        let graph = self.indexed_graph(plan, &files, &mut bound, &mut notes)?;
        check_entries(code, purpose, &graph, &config, &mut notes)?;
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
            attempt,
            ..
        } = plan;
        let trace = plan.traces(self);

        if !shared {
            bound.places.clear();
        }
        let current = Decisions::default();
        let decisions = attempt.map_or(&current, |a| &a.decisions);
        let traced = Traced {
            bound,
            decisions,
            usage_only: false,
            paired,
        };
        let resolver: &dyn SourceLinks = if trace { &traced } else { bound };
        let links = ((shared || trace) && needs.graph).then_some(resolver);
        let testing = purpose == Purpose::Change && needs_tests(config, purpose);
        let mut graph = self.extract(
            code.root,
            config,
            files,
            &plan,
            links,
            (testing && (paired || trace)).then_some(resolver),
        )?;
        type_coverage(config, &graph, notes);
        notes.append(&mut graph.build_notes);
        if needs.usage {
            self.add_usage(
                config,
                files,
                &mut graph,
                bound,
                notes,
                trace.then_some(decisions),
            );
        }
        if self.strict_links {
            decisions.require_test_pairs(&graph, code.root, files, bound, paired);
        }
        if trace && !paired {
            let decisions = current;
            let side = plan.side();
            let counts = decisions.report(files, config, self.strict_links, side)?;
            if self.verbose_links {
                notes.extend(counts);
            }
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

    pub(super) fn paired(
        &self,
        code: &Code,
        config: &LoadedConfig,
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
        Some(self.indexes.as_ref()?.select(code.root == code.named_root))
    }

    fn add_usage(
        &self,
        config: &LoadedConfig,
        files: &[SourceFile],
        graph: &mut crate::ArchGraph,
        bound: &mut BoundScip<'_>,
        notes: &mut Vec<String>,
        decisions: Option<&Decisions>,
    ) {
        if !bound.allow_types {
            bound.places.clear();
        }
        bound.retain_current_uses();
        if let Some(d) = decisions {
            bound.mask_uses(d.masked_uses());
        }
        let policies = crate::policy::PolicyIndex::new(config.clone());
        let tests = crate::rules::test_files(graph, &policies);
        let usage = match decisions {
            Some(decisions) => {
                let traced = Traced {
                    bound,
                    decisions,
                    paired: false,
                    usage_only: true,
                };
                find_unused(
                    files,
                    &tests,
                    &self.frontends,
                    bound,
                    Some(&traced),
                    Some(&|request, found| traced.record(request, found)),
                )
            }
            None => find_unused(files, &tests, &self.frontends, bound, None, None),
        };
        graph.unused_functions = usage
            .unused
            .into_iter()
            .filter(|function| {
                let policy = policies.for_language_path(&function.language, &function.file);
                let report_tests = policy
                    .rule("no_unused_code")
                    .is_some_and(|r| r.enabled && r.params.test_only);
                if function.ambiguous
                    && report_tests
                    && !function.in_test
                    && !tests.contains(function.file.as_path())
                {
                    notes.push(format!(
                        "no_unused_code skips {}:{} because the test reference to {} is ambiguous",
                        function.file.display(),
                        function.line,
                        function.signature
                    ));
                }
                !function.ambiguous && (!function.test_only || report_tests)
            })
            .collect();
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

/// An index knows one version of the code. In a file that the change edits, it would decide
/// in one version and not in the other, and the difference would look like a new finding.
fn is_same_in_other_version(code: &Code, file: &SourceFile) -> bool {
    code.compared_with.is_none_or(|(other, _)| {
        let other = fs::read(other.join(&file.relative_path));
        other.is_ok_and(|contents| contents == file.contents.as_bytes())
    })
}

pub(super) struct Extraction<'a> {
    code: &'a Code<'a>,
    config: &'a LoadedConfig,
    purpose: Purpose,
    needs: ScipNeeds,
    shared: bool,
    paired: bool,
    attempt: Option<&'a super::view::Attempt>,
    synthetic: bool,
}

impl Extraction<'_> {
    pub(super) fn with_tests(&self) -> bool {
        needs_tests(self.config, self.purpose)
    }

    pub(super) fn read(
        &self,
        frontend: &dyn archmonitor_plugin_api::LanguageFrontend,
        cx: &archmonitor_plugin_api::ExtractContext,
        files: &[SourceFile],
        links: Option<&dyn SourceLinks>,
    ) -> Result<archmonitor_plugin_api::LanguageFacts, FacadeError> {
        let cache = self
            .attempt
            .filter(|_| frontend.source_only())
            .map(|a| &a.plugins);
        if let Some(facts) = cache.and_then(|c| c.borrow().get(&frontend.id()).cloned()) {
            return Ok(facts);
        }
        let facts = match links {
            Some(links) => frontend.extract_with_links(cx, files, links),
            None => frontend.extract(cx, files),
        }
        .map_err(|source| FacadeError::Frontend {
            language: frontend.id().to_string(),
            source,
        })?;
        if let Some(cache) = cache {
            cache.borrow_mut().insert(frontend.id(), facts.clone());
        }
        Ok(facts)
    }

    fn traces(&self, facade: &CheckFacade) -> bool {
        !self.synthetic && (self.paired || facade.tracing(self.config))
    }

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
    needs.tests &= purpose == Purpose::Change;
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

fn type_coverage(config: &LoadedConfig, graph: &crate::ArchGraph, notes: &mut Vec<String>) {
    if config.turns_on("no_type_cycles") || config.turns_on("no_base_uses_derived") {
        for (file, line) in &graph.ambiguous_type_uses {
            notes.push(format!(
                "{}:{line}: skipped ambiguous type reference",
                file.display()
            ));
        }
    }
}
fn check_entries(
    code: &Code<'_>,
    purpose: Purpose,
    graph: &crate::ArchGraph,
    config: &LoadedConfig,
    notes: &mut Vec<String>,
) -> Result<(), FacadeError> {
    if code.has_all_roots
        && matches!(purpose, Purpose::Check | Purpose::Change)
        && config.turns_on("no_unreachable_files")
    {
        crate::rules::check_entry_files(graph, config, notes).map_err(FacadeError::Message)?;
    }
    Ok(())
}

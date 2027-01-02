//! Discover a source view once before extracting its graph.
use super::{
    coverage_notes, ignored_config_notes, resolved_config_path, CheckFacade, CheckOptions, Code,
    Excluded, FacadeError, LanguageFrontend, LoadedConfig, Pipeline, Purpose, SourceFile,
};
use crate::config::load_config;
use crate::coverage::unmatched_setting_notes;

pub(super) struct View<'a> {
    code: &'a Code<'a>,
    options: &'a CheckOptions,
    pub(super) config: LoadedConfig,
    files: Vec<SourceFile>,
    manifests: Vec<SourceFile>,
    notes: Vec<String>,
    excluded: Excluded,
}

use super::links::{Decisions, PairPlan};
use super::Base;
use crate::scip::Scip;
use std::rc::Rc;

#[derive(Default)]
pub(super) struct Attempt {
    pub(super) plugins: std::cell::RefCell<
        std::collections::HashMap<
            archmonitor_plugin_api::LanguageId,
            archmonitor_plugin_api::LanguageFacts,
        >,
    >,
    pub(super) index: Rc<Scip>,
    pub(super) decisions: Decisions,
}

impl CheckFacade {
    pub(super) fn prepare_view<'a>(
        &self,
        code: &'a Code<'a>,
        options: &'a CheckOptions,
    ) -> Result<View<'a>, FacadeError> {
        let config_path = resolved_config_path(options);
        let mut config = load_config(&options.project_root, config_path.as_deref())?;
        let frontend_refs: Vec<&dyn LanguageFrontend> = self
            .frontends
            .iter()
            .map(|frontend| frontend.as_ref())
            .collect();
        let mut discovery = code.discover(&mut config, &options.project_root, &frontend_refs)?;
        config.nested = std::mem::take(&mut discovery.nested);
        let mut notes = ignored_config_notes(&config);
        notes.append(&mut discovery.unreadable);
        notes.extend(coverage_notes(
            &config,
            &frontend_refs,
            &discovery.files,
            !discovery.manifests.is_empty(),
        ));
        Ok(View {
            code,
            options,
            config,
            files: discovery.files,
            manifests: discovery.manifests,
            excluded: discovery.excluded,
            notes,
        })
    }

    pub(super) fn extract_view(
        &self,
        view: View<'_>,
        purpose: Purpose,
    ) -> Result<Pipeline, FacadeError> {
        self.run_view(view, purpose, None)
    }

    pub(super) fn extract_pair(
        &self,
        before: View<'_>,
        after: View<'_>,
        base: &Base,
    ) -> Result<(Pipeline, Pipeline), FacadeError> {
        let Some((old, new)) = self.pair_for(&before).zip(self.pair_for(&after)) else {
            let left = self.extract_view(before, Purpose::Change)?;
            let right = self.extract_view(after, Purpose::Change)?;
            return Ok((left, right));
        };
        let inputs = [
            (before.code, before.options, before.notes.len()),
            (after.code, after.options, after.notes.len()),
        ];
        let mut attempts = [old, new].map(|index| Attempt {
            index,
            ..Attempt::default()
        });
        let mut views = [
            self.run_view(before, Purpose::Change, Some(&attempts[0]))?,
            self.run_view(after, Purpose::Change, Some(&attempts[1]))?,
        ];
        let pairs = PairPlan::new(&base.renames);
        loop {
            let changes = pairs.align(&views, &mut attempts);
            if !changes.contains(&true) {
                break;
            }
            for i in (0..2).filter(|&i| changes[i]) {
                let (code, options, count) = inputs[i];
                let view = View::retry(&mut views[i], code, options, count);
                views[i] = self.run_view(view, Purpose::Change, Some(&attempts[i]))?;
            }
        }
        self.report_pair(attempts, &mut views)?;
        let [left, right] = views;
        Ok((left, right))
    }

    fn report_pair(
        &self,
        attempts: [Attempt; 2],
        views: &mut [Pipeline; 2],
    ) -> Result<(), FacadeError> {
        if !self.verbose_links && !self.strict_links {
            return Ok(());
        }
        for ((attempt, v), side) in attempts.into_iter().zip(views).zip(["base", "current"]) {
            let counts = attempt
                .decisions
                .report(&v.files, &v.config, self.strict_links, side)?;
            if self.verbose_links {
                v.notes.extend(counts);
            }
        }
        Ok(())
    }

    fn pair_for(&self, view: &View<'_>) -> Option<Rc<Scip>> {
        self.paired(view.code, &view.config, Purpose::Change)
    }

    fn run_view(
        &self,
        view: View<'_>,
        purpose: Purpose,
        attempt: Option<&Attempt>,
    ) -> Result<Pipeline, FacadeError> {
        let View {
            code,
            options,
            config,
            files,
            manifests,
            excluded,
            mut notes,
        } = view;
        let mut pipeline = self.pipeline(code, options, config, files, purpose, attempt)?;
        pipeline.excluded = excluded;
        self.read_projects(&mut pipeline, manifests);
        if !pipeline.files.is_empty() {
            notes.extend(unmatched_setting_notes(&pipeline.config, &pipeline.graph));
        }
        notes.append(&mut pipeline.notes);
        pipeline.notes = notes;
        Ok(pipeline)
    }
}

impl<'a> View<'a> {
    fn retry(
        v: &mut Pipeline,
        code: &'a Code<'a>,
        options: &'a CheckOptions,
        count: usize,
    ) -> Self {
        v.notes.truncate(count);
        Self {
            code,
            options,
            config: v.config.clone(),
            files: std::mem::take(&mut v.files),
            manifests: std::mem::take(&mut v.graph.manifests),
            notes: std::mem::take(&mut v.notes),
            excluded: std::mem::take(&mut v.excluded),
        }
    }
}

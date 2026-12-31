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
    notes: Vec<String>,
    excluded: Excluded,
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
        notes.extend(coverage_notes(&config, &frontend_refs, &discovery.files));
        Ok(View {
            code,
            options,
            config,
            files: discovery.files,
            excluded: discovery.excluded,
            notes,
        })
    }

    pub(super) fn extract_view(
        &self,
        view: View<'_>,
        purpose: Purpose,
    ) -> Result<Pipeline, FacadeError> {
        let View {
            code,
            options,
            config,
            files,
            excluded,
            mut notes,
        } = view;
        let mut pipeline = self.pipeline(code, options, config, files, purpose)?;
        pipeline.excluded = excluded;
        if !pipeline.files.is_empty() {
            notes.extend(unmatched_setting_notes(&pipeline.config, &pipeline.graph));
        }
        notes.append(&mut pipeline.notes);
        pipeline.notes = notes;
        Ok(pipeline)
    }
}

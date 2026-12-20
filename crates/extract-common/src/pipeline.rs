use crate::functions::{extract_functions, FunctionSyntax};
use crate::ts::{collect_error_diagnostics, language_from_fn, parse_source};
use archmonitor_plugin_api::{
    ExtractContext, FrontendError, LanguageFacts, LanguageId, SourceFile,
};
use tree_sitter::{Language, Tree};

/// Language hooks filled in by each frontend. The pipeline sequence stays one path:
/// parse file, collect declarations, resolve dependencies, emit facts, attach diagnostics.
pub trait FrontendHooks {
    fn language_id(&self) -> LanguageId;
    fn language_for_file(&self, file: &SourceFile) -> Language;

    fn collect_file(
        &self,
        cx: &ExtractContext,
        file: &SourceFile,
        tree: &Tree,
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError>;

    fn resolve(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
        facts: &mut LanguageFacts,
    ) -> Result<(), FrontendError>;

    fn function_syntax(&self) -> Option<&'static FunctionSyntax> {
        None
    }
}

pub fn run_frontend_pipeline<H: FrontendHooks>(
    hooks: &H,
    cx: &ExtractContext,
    files: &[SourceFile],
) -> Result<LanguageFacts, FrontendError> {
    let mut facts = LanguageFacts::new(hooks.language_id());
    for file in files {
        let language = language_from_fn(hooks.language_for_file(file));
        match parse_source(language, &file.contents) {
            Ok(tree) => {
                facts
                    .diagnostics
                    .extend(collect_error_diagnostics(file, &tree));
                hooks.collect_file(cx, file, &tree, &mut facts)?;
                if let Some(syntax) = hooks.function_syntax() {
                    facts
                        .functions
                        .extend(extract_functions(file, &tree, syntax));
                }
            }
            Err(err) => {
                facts
                    .diagnostics
                    .push(archmonitor_plugin_api::ParseDiagnostic {
                        file: file.relative_path.clone(),
                        line: None,
                        message: err.to_string(),
                    });
            }
        }
    }
    hooks.resolve(cx, files, &mut facts)?;
    Ok(facts)
}

//! External language plugins: executables on `PATH` that speak the JSON
//! protocol.

mod candidates;
mod limits;
mod process;

pub use limits::Limits;

use archmonitor_plugin_api::{
    ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, LanguageId, PluginRequest,
    PluginResponse, SourceFile, PROTOCOL_VERSION,
};
use candidates::Candidate;
use limits::TIMEOUT_VARIABLE;
use process::{Failure, Finished};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

/// External language plugin adapted to [`LanguageFrontend`].
pub struct ExternalPluginFrontend {
    language: LanguageId,
    extensions: Vec<String>,
    extension_refs: Vec<&'static str>,
    path: PathBuf,
    /// How long the plugin may take to extract the facts of a project.
    limit: Option<Duration>,
}

impl ExternalPluginFrontend {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }
}

impl LanguageFrontend for ExternalPluginFrontend {
    fn source_only(&self) -> bool {
        true
    }

    fn id(&self) -> LanguageId {
        self.language.clone()
    }

    fn file_extensions(&self) -> &[&str] {
        &self.extension_refs
    }

    fn extract(
        &self,
        cx: &ExtractContext,
        files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        let request = PluginRequest::new(cx.clone(), files.to_vec());
        let call = Call {
            path: &self.path,
            limit: self.limit,
            request: "request with files",
        };
        Ok(call.send(&request)?.facts)
    }
}

struct PluginWireResponse {
    facts: LanguageFacts,
    file_extensions: Vec<String>,
}

/// A plugin on `PATH` that did not answer the empty request used to probe it.
pub struct BrokenPlugin {
    pub language: String,
    pub path: PathBuf,
    pub error: FrontendError,
}

#[derive(Default)]
pub struct ExternalPlugins {
    pub loaded: Vec<ExternalPluginFrontend>,
    pub broken: Vec<BrokenPlugin>,
}

pub fn discover_external_plugins(builtin_ids: &HashSet<String>, limits: Limits) -> ExternalPlugins {
    let candidates = candidates::on_path(builtin_ids);
    let answers = load_all(&candidates, limits);

    // In the order found, so that the same plugin gets a contested id each time.
    let mut plugins = ExternalPlugins::default();
    for (candidate, answer) in candidates.into_iter().zip(answers) {
        let loaded = answer.and_then(|plugin| with_free_id(plugin, builtin_ids, &plugins.loaded));
        match loaded {
            Ok(plugin) => plugins.loaded.push(plugin),
            Err(error) => plugins.broken.push(BrokenPlugin {
                language: candidate.language,
                path: candidate.path,
                error,
            }),
        }
    }

    plugins
        .loaded
        .sort_by(|left, right| left.language.as_str().cmp(right.language.as_str()));
    plugins
}

/// Ask all plugins at the same time, so that the wait is that of the slowest
/// one and not the sum. The answers are in the order of the candidates.
fn load_all(
    candidates: &[Candidate],
    limits: Limits,
) -> Vec<Result<ExternalPluginFrontend, FrontendError>> {
    thread::scope(|scope| {
        let asked: Vec<_> = candidates
            .iter()
            .map(|candidate| {
                let ask = move || load_plugin(candidate, limits);
                thread::Builder::new().spawn_scoped(scope, ask)
            })
            .collect();
        let answers = asked.into_iter().zip(candidates);
        answers
            .map(|(asked, candidate)| match asked {
                Ok(thread) => thread
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic)),
                // Without a thread to spare, ask on this one.
                Err(_) => load_plugin(candidate, limits),
            })
            .collect()
    })
}

/// The plugin, unless a built-in language or another plugin has its id.
fn with_free_id(
    plugin: ExternalPluginFrontend,
    builtin_ids: &HashSet<String>,
    loaded: &[ExternalPluginFrontend],
) -> Result<ExternalPluginFrontend, FrontendError> {
    let id = plugin.language.as_str();
    if builtin_ids.contains(id) || loaded.iter().any(|other| other.language.as_str() == id) {
        let path = plugin.path.display();
        return Err(FrontendError::msg(format!(
            "plugin {path} reports the language id '{id}', which is taken"
        )));
    }
    Ok(plugin)
}

/// Send the request without files that tells what the plugin reads.
fn load_plugin(
    candidate: &Candidate,
    limits: Limits,
) -> Result<ExternalPluginFrontend, FrontendError> {
    let probe_context = ExtractContext {
        project_root: PathBuf::from("."),
        roots: Vec::new(),
        files: Vec::new(),
        with_tests: false,
    };
    let call = Call {
        path: &candidate.path,
        limit: limits.startup,
        request: "start-up request",
    };
    let response = call.send(&PluginRequest::new(probe_context, Vec::new()))?;
    let mut extensions = response.file_extensions;
    let language = match response.facts.language.as_str() {
        "" => candidate.language.clone(),
        reported => reported.to_string(),
    };
    if extensions.is_empty() {
        extensions.push(language.clone());
    }
    extensions = extensions
        .into_iter()
        .map(|ext| ext.trim_start_matches('.').to_string())
        .filter(|ext| !ext.is_empty())
        .collect();

    let extension_refs = leak_extensions(&extensions);
    Ok(ExternalPluginFrontend {
        language: LanguageId::new(language),
        extensions,
        extension_refs,
        path: candidate.path.clone(),
        limit: limits.extraction,
    })
}

/// One request to a plugin.
struct Call<'a> {
    path: &'a Path,
    limit: Option<Duration>,
    /// The name of the request in the message about a plugin that is too slow.
    request: &'a str,
}

impl Call<'_> {
    fn send(&self, request: &PluginRequest) -> Result<PluginWireResponse, FrontendError> {
        let payload = serde_json::to_vec(request)?;
        let finished = match process::run(self.path, payload, self.limit) {
            Ok(finished) => finished,
            Err(Failure::Io(error)) => return Err(error.into()),
            Err(Failure::TimedOut) => return Err(self.too_slow()),
        };
        self.read(finished)
    }

    fn too_slow(&self) -> FrontendError {
        let seconds = self.limit.map_or(0, |limit| limit.as_secs());
        FrontendError::msg(format!(
            "plugin {} did not answer the {} within {seconds} s and was stopped \
             ({TIMEOUT_VARIABLE} sets the limit in seconds)",
            self.path.display(),
            self.request
        ))
    }

    fn read(&self, finished: Finished) -> Result<PluginWireResponse, FrontendError> {
        let path = self.path.display();
        if !finished.status.success() {
            let stderr = String::from_utf8_lossy(&finished.stderr);
            return Err(FrontendError::msg(format!(
                "plugin {path} exited with {}: {stderr}",
                finished.status
            )));
        }

        // A failed write is only the cause when the plugin claims to have succeeded.
        if let Err(err) = finished.written {
            if err.kind() != std::io::ErrorKind::BrokenPipe {
                return Err(err.into());
            }
        }

        let value: serde_json::Value = serde_json::from_slice(&finished.stdout)?;
        let file_extensions = value
            .get("file_extensions")
            .and_then(|item| item.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let response: PluginResponse = serde_json::from_value(value)?;
        if response.protocol_version != PROTOCOL_VERSION {
            return Err(FrontendError::msg(format!(
                "plugin {path} returned protocol version {}, expected {PROTOCOL_VERSION}",
                response.protocol_version
            )));
        }
        Ok(PluginWireResponse {
            facts: response.facts,
            file_extensions,
        })
    }
}

fn leak_extensions(extensions: &[String]) -> Vec<&'static str> {
    extensions
        .iter()
        .map(|extension| Box::leak(extension.clone().into_boxed_str()) as &'static str)
        .collect()
}

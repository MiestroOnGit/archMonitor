use archmonitor_plugin_api::{
    ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, LanguageId, PluginRequest,
    PluginResponse, SourceFile, PROTOCOL_VERSION,
};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const PLUGIN_PREFIX: &str = "archmonitor-plugin-";

/// External language plugin adapted to [`LanguageFrontend`].
pub struct ExternalPluginFrontend {
    language: LanguageId,
    extensions: Vec<String>,
    extension_refs: Vec<&'static str>,
    path: PathBuf,
}

impl ExternalPluginFrontend {
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }

    fn invoke(
        &self,
        context: ExtractContext,
        files: Vec<SourceFile>,
    ) -> Result<PluginWireResponse, FrontendError> {
        invoke_plugin(&self.path, context, files)
    }
}

impl LanguageFrontend for ExternalPluginFrontend {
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
        let response = self.invoke(cx.clone(), files.to_vec())?;
        Ok(response.facts)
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

pub fn discover_external_plugins(builtin_ids: &HashSet<String>) -> ExternalPlugins {
    let mut plugins = ExternalPlugins::default();
    let mut seen = HashSet::new();

    for dir in path_dirs() {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Some(language) = plugin_language_id(&path) else {
                continue;
            };
            if builtin_ids.contains(&language) || seen.contains(&language) {
                continue;
            }
            // Like a shell, pass over a file that cannot run and keep looking.
            if !is_executable(&path) {
                continue;
            }
            seen.insert(language.clone());
            let loaded = load_plugin(&path, &language)
                .and_then(|plugin| with_free_id(plugin, builtin_ids, &plugins.loaded));
            match loaded {
                Ok(plugin) => plugins.loaded.push(plugin),
                Err(error) => plugins.broken.push(BrokenPlugin {
                    language,
                    path,
                    error,
                }),
            }
        }
    }

    plugins
        .loaded
        .sort_by(|left, right| left.language.as_str().cmp(right.language.as_str()));
    plugins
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

fn load_plugin(path: &Path, language: &str) -> Result<ExternalPluginFrontend, FrontendError> {
    let probe_context = ExtractContext {
        project_root: PathBuf::from("."),
        roots: Vec::new(),
        files: Vec::new(),
    };
    let response = invoke_plugin(path, probe_context, Vec::new())?;
    let mut extensions = response.file_extensions;
    let language = match response.facts.language.as_str() {
        "" => language.to_string(),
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
        path: path.to_path_buf(),
    })
}

fn invoke_plugin(
    path: &Path,
    context: ExtractContext,
    files: Vec<SourceFile>,
) -> Result<PluginWireResponse, FrontendError> {
    let request = PluginRequest::new(context, files);
    let payload = serde_json::to_vec(&request)?;

    let mut child = Command::new(path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    // Write on another thread. A plugin that prints before it has read all of
    // its input would otherwise block on a full pipe while this side does too.
    let stdin = child.stdin.take();
    let writer = std::thread::spawn(move || stdin.map(|mut pipe| pipe.write_all(&payload)));
    let output = child.wait_with_output()?;
    let written = writer.join();
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(FrontendError::msg(format!(
            "plugin {} exited with {}: {stderr}",
            path.display(),
            output.status
        )));
    }

    // A failed write is only the cause when the plugin claims to have succeeded.
    if let Ok(Some(Err(err))) = written {
        if err.kind() != std::io::ErrorKind::BrokenPipe {
            return Err(err.into());
        }
    }

    let value: serde_json::Value = serde_json::from_slice(&output.stdout)?;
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
            "plugin {} returned protocol version {}, expected {PROTOCOL_VERSION}",
            path.display(),
            response.protocol_version
        )));
    }
    Ok(PluginWireResponse {
        facts: response.facts,
        file_extensions,
    })
}

fn plugin_language_id(path: &Path) -> Option<String> {
    let name = plugin_file_name(path)?;
    let language = name.strip_prefix(PLUGIN_PREFIX)?;
    if language.is_empty() || language.contains('.') {
        return None;
    }
    Some(language.to_string())
}

fn plugin_file_name(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    Some(strip_exe_suffix(name))
}

fn strip_exe_suffix(name: &str) -> &str {
    #[cfg(windows)]
    {
        if name.len() >= 4 && name.as_bytes()[name.len() - 4..].eq_ignore_ascii_case(b".exe") {
            &name[..name.len() - 4]
        } else {
            name
        }
    }
    #[cfg(not(windows))]
    {
        name
    }
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default()
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    }
}

fn leak_extensions(extensions: &[String]) -> Vec<&'static str> {
    extensions
        .iter()
        .map(|extension| Box::leak(extension.clone().into_boxed_str()) as &'static str)
        .collect()
}

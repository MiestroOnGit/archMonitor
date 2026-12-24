use crate::plugin::{discover_external_plugins, ExternalPlugins, Limits};
use anyhow::Result;
use archmonitor_plugin_api::LanguageFrontend;
use std::collections::HashSet;

pub struct RegisteredFrontend {
    pub id: String,
    pub extensions: Vec<String>,
    pub origin: String,
}

pub fn builtin_frontends() -> Vec<Box<dyn LanguageFrontend>> {
    vec![
        Box::new(lang_java::JavaFrontend),
        Box::new(lang_typescript::TypeScriptFrontend),
        Box::new(lang_javascript::JavaScriptFrontend),
        Box::new(lang_python::PythonFrontend),
        Box::new(lang_c::CFrontend),
        Box::new(lang_cpp::CppFrontend),
        Box::new(lang_rust::RustFrontend),
        Box::new(lang_csharp::CSharpFrontend),
        Box::new(lang_go::GoFrontend),
        Box::new(lang_kotlin::KotlinFrontend),
        Box::new(lang_stub::StubFrontend),
    ]
}

pub fn frontends() -> Vec<Box<dyn LanguageFrontend>> {
    let mut frontends = builtin_frontends();
    let plugins = external_plugins(&frontends).unwrap_or_else(|error| {
        // The callers take a list and cannot pass an error on. None of them
        // has printed anything yet.
        eprintln!("archmonitor: {error:#}");
        std::process::exit(2)
    });
    for broken in &plugins.broken {
        eprintln!("archmonitor: skipping external plugin: {}", broken.error);
    }
    for plugin in plugins.loaded {
        frontends.push(Box::new(plugin));
    }
    frontends
}

pub fn registered_languages() -> Result<Vec<RegisteredFrontend>> {
    let builtins = builtin_frontends();
    let mut languages: Vec<RegisteredFrontend> = builtins
        .iter()
        .map(|frontend| RegisteredFrontend {
            id: frontend.id().to_string(),
            extensions: frontend
                .file_extensions()
                .iter()
                .map(|ext| ext.to_string())
                .collect(),
            origin: "built-in".into(),
        })
        .collect();

    let plugins = external_plugins(&builtins)?;
    languages.extend(plugins.loaded.iter().map(|plugin| RegisteredFrontend {
        id: plugin.id().to_string(),
        extensions: plugin.extensions().to_vec(),
        origin: format!("plugin {}", plugin.path().display()),
    }));
    languages.extend(plugins.broken.iter().map(|plugin| RegisteredFrontend {
        id: plugin.language.clone(),
        extensions: Vec::new(),
        origin: format!(
            "broken plugin {}: {}",
            plugin.path.display(),
            plugin.error.to_string().trim_end()
        ),
    }));
    Ok(languages)
}

/// Start the plugins on `PATH`, except those for a built-in language. A time
/// limit that cannot be read is an error, whether there are plugins or not.
fn external_plugins(builtins: &[Box<dyn LanguageFrontend>]) -> Result<ExternalPlugins> {
    let limits = Limits::from_env()?;
    let builtin_ids: HashSet<String> = builtins
        .iter()
        .map(|frontend| frontend.id().as_str().to_string())
        .collect();
    Ok(discover_external_plugins(&builtin_ids, limits))
}

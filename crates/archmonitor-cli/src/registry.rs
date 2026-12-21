use crate::plugin::discover_external_plugins;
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
    let builtin_ids: HashSet<String> = frontends
        .iter()
        .map(|frontend| frontend.id().as_str().to_string())
        .collect();
    let plugins = discover_external_plugins(&builtin_ids);
    for broken in &plugins.broken {
        eprintln!("archmonitor: skipping external plugin: {}", broken.error);
    }
    for plugin in plugins.loaded {
        frontends.push(Box::new(plugin));
    }
    frontends
}

pub fn registered_languages() -> Vec<RegisteredFrontend> {
    let builtins = builtin_frontends();
    let builtin_ids: HashSet<String> = builtins
        .iter()
        .map(|frontend| frontend.id().as_str().to_string())
        .collect();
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

    let plugins = discover_external_plugins(&builtin_ids);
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
    languages
}

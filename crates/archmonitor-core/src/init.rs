use crate::init_hooks::write_build_hooks;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub use crate::init_hooks::InitError;

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".idea",
    ".gradle",
    "node_modules",
    "target",
    "build",
    "dist",
    "out",
    "__pycache__",
    ".venv",
    "venv",
];

const BUILD_FILES: &[&str] = &[
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "package.json",
    "CMakeLists.txt",
    "Cargo.toml",
    "MODULE.bazel",
    "WORKSPACE",
    "WORKSPACE.bazel",
];

#[derive(Clone, Debug)]
pub struct InitOptions {
    pub project_root: PathBuf,
    pub add_hooks: bool,
}

#[derive(Clone, Debug, Default)]
pub struct InitResult {
    pub written: Vec<PathBuf>,
    pub detected_languages: Vec<String>,
    pub detected_build_files: Vec<String>,
}

pub fn init_project(options: &InitOptions) -> Result<InitResult, InitError> {
    let root = &options.project_root;
    if let Some(existing) = existing_config(root) {
        return Err(InitError::AlreadyInitialized(existing));
    }

    let detected_languages = detect_languages(root);
    let detected_build_files = detect_build_files(root);
    let yaml = render_config(root, &detected_languages, &detected_build_files);
    let yaml_path = root.join("archmonitor.yaml");
    write_file(&yaml_path, &yaml)?;

    let exclude_path = root.join("archmonitor.exclude");
    if !exclude_path.exists() {
        write_file(&exclude_path, EXCLUDE_FILE)?;
    }

    let mut written = vec![yaml_path];
    if exclude_path.exists() {
        written.push(exclude_path);
    }

    if options.add_hooks {
        written.extend(write_build_hooks(root, &detected_build_files)?);
    }

    Ok(InitResult {
        written,
        detected_languages,
        detected_build_files,
    })
}

pub fn detect_languages(project_root: &Path) -> Vec<String> {
    let scan = scan_project(project_root);
    let mut languages = BTreeSet::new();

    if scan.saw_java_source
        || scan.build_files.contains("pom.xml")
        || scan.build_files.contains("build.gradle")
        || scan.build_files.contains("build.gradle.kts")
    {
        languages.insert("java".to_string());
    }
    if scan.saw_typescript_source || scan.saw_tsconfig {
        languages.insert("typescript".to_string());
    }
    if scan.saw_javascript_source
        || (scan.build_files.contains("package.json")
            && !scan.saw_typescript_source
            && !scan.saw_tsconfig)
    {
        languages.insert("javascript".to_string());
    }
    if scan.saw_python_source {
        languages.insert("python".to_string());
    }
    if scan.saw_cpp_source {
        languages.insert("cpp".to_string());
    }
    if scan.saw_c_source || (scan.saw_c_header && !scan.saw_cpp_source) {
        languages.insert("c".to_string());
    }
    if scan.build_files.contains("CMakeLists.txt") && !scan.saw_c_source && !scan.saw_cpp_source {
        languages.insert("cpp".to_string());
    }
    if scan.saw_rust_source || scan.build_files.contains("Cargo.toml") {
        languages.insert("rust".to_string());
    }
    if scan.saw_stub_source {
        languages.insert("stub".to_string());
    }

    languages.into_iter().collect()
}

fn detect_build_files(project_root: &Path) -> Vec<String> {
    scan_project(project_root).build_files.into_iter().collect()
}

#[derive(Default)]
struct ProjectScan {
    build_files: BTreeSet<String>,
    saw_java_source: bool,
    saw_typescript_source: bool,
    saw_javascript_source: bool,
    saw_python_source: bool,
    saw_c_source: bool,
    saw_c_header: bool,
    saw_cpp_source: bool,
    saw_rust_source: bool,
    saw_stub_source: bool,
    saw_tsconfig: bool,
}

fn scan_project(project_root: &Path) -> ProjectScan {
    let mut scan = ProjectScan::default();
    if !project_root.exists() {
        return scan;
    }

    let walker = WalkDir::new(project_root)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            if entry.file_type().is_dir() {
                return !SKIP_DIRS.iter().any(|skip| *skip == name);
            }
            true
        });

    for entry in walker.filter_map(Result::ok) {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if BUILD_FILES.iter().any(|build| *build == name.as_ref()) {
            scan.build_files.insert(name.as_ref().to_string());
        }
        if name.as_ref() == "tsconfig.json" {
            scan.saw_tsconfig = true;
        }
        match entry
            .path()
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
        {
            "java" => scan.saw_java_source = true,
            "ts" | "tsx" => scan.saw_typescript_source = true,
            "js" | "jsx" | "mjs" | "cjs" => scan.saw_javascript_source = true,
            "py" => scan.saw_python_source = true,
            "c" => scan.saw_c_source = true,
            "h" => scan.saw_c_header = true,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => scan.saw_cpp_source = true,
            "rs" => scan.saw_rust_source = true,
            "stub" => scan.saw_stub_source = true,
            _ => {}
        }
    }
    scan
}

fn existing_config(root: &Path) -> Option<PathBuf> {
    for name in ["archmonitor.yaml", "archmonitor.yml", "archmonitor.toml"] {
        let path = root.join(name);
        if path.exists() {
            return Some(path);
        }
    }
    None
}

fn write_file(path: &Path, contents: &str) -> Result<(), InitError> {
    fs::write(path, contents).map_err(|source| InitError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn render_config(root: &Path, languages: &[String], build_files: &[String]) -> String {
    let roots = detect_roots(root);
    let languages_label = if languages.is_empty() {
        "none".to_string()
    } else {
        languages.join(", ")
    };
    let build_label = if build_files.is_empty() {
        "none".to_string()
    } else {
        build_files.join(", ")
    };

    let mut yaml = String::new();
    yaml.push_str("# archMonitor configuration\n");
    yaml.push_str("# Generated by `archmonitor init`.\n");
    yaml.push_str(&format!("# Detected languages: {languages_label}\n"));
    yaml.push_str(&format!("# Detected build files: {build_label}\n"));
    yaml.push_str("# Enabled rules inherit top-level severity unless they set their own.\n");
    yaml.push_str("# Commented rules are present with defaults and stay off until enabled.\n\n");
    yaml.push_str("version: 1\n");
    yaml.push_str(&format!("roots: [{}]\n", format_roots(&roots)));
    yaml.push_str("severity: warn\n");
    yaml.push_str("exclude:\n");
    yaml.push_str("  - \"**/node_modules/**\"\n");
    yaml.push_str("  - \"**/target/**\"\n");
    yaml.push_str("  - \"**/build/**\"\n");
    yaml.push_str("  - \"**/dist/**\"\n");
    yaml.push_str("exclude_from: archmonitor.exclude\n\n");
    yaml.push_str("rules:\n");
    yaml.push_str("  min_interface_implementations:\n");
    yaml.push_str("    min: 1\n");
    yaml.push_str("  max_package_width: 20\n");
    yaml.push_str("  max_package_depth: 8\n");
    yaml.push_str("  max_injected_dependencies: 8\n");
    yaml.push_str("  no_package_cycles: true\n");
    yaml.push_str("  # Extra rules stay commented until you enable them.\n");
    yaml.push_str("  # no_internal_imports: true\n");
    yaml.push_str("  # no_nested_types:\n");
    yaml.push_str("  #   allow_static_nested: false\n");
    yaml.push_str("  # max_package_fan_out: 12\n");
    yaml.push_str("  # no_production_depends_on_test: true\n");
    yaml.push_str("  # forbidden_dependencies:\n");
    yaml.push_str("  #   forbidden: []\n");
    yaml.push_str("  # max_types_per_package: 20\n");
    yaml.push_str("  # max_types_per_file: 8\n");
    yaml.push_str("  # max_lines_per_file: 400\n");
    yaml.push_str("  # max_function_lines: 80\n");
    yaml.push_str("  # max_nesting_depth: 4\n");
    yaml.push_str("  # max_cyclomatic_complexity: 15\n");
    yaml.push_str("  # Layer/direction rules stay commented until layers are named.\n");
    yaml.push_str("  # package_dependency_direction:\n");
    yaml.push_str("  #   layers: []\n");

    if languages.len() > 1 {
        yaml.push_str("\n# Multiple languages detected. Uncomment and edit overrides as needed.\n");
        yaml.push_str("# overrides:\n");
        for language in languages {
            yaml.push_str(&format!("#   - languages: [{language}]\n"));
            yaml.push_str("#     rules:\n");
            yaml.push_str("#       max_package_width: 20\n");
        }
    }

    yaml.push('\n');
    yaml
}

fn detect_roots(root: &Path) -> Vec<String> {
    if root.join("src").is_dir() {
        vec!["src".into()]
    } else {
        vec![".".into()]
    }
}

fn format_roots(roots: &[String]) -> String {
    roots
        .iter()
        .map(|root| {
            if root == "." {
                "\".\"".into()
            } else {
                root.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

const EXCLUDE_FILE: &str = "\
# One glob or concrete path per line.
# Blank lines and comments are ignored.
# Use this file for long legacy exclude lists.
#
# **/legacy/**
";

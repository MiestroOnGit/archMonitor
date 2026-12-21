use crate::config::SCHEMA_URL;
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
    "bin",
    "obj",
];

const BUILD_FILES: &[&str] = &[
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "package.json",
    "CMakeLists.txt",
    "Cargo.toml",
    "go.mod",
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
    insert_language(&mut languages, "java", scan.has_java());
    insert_language(&mut languages, "typescript", scan.has_typescript());
    insert_language(&mut languages, "javascript", scan.has_javascript());
    insert_language(&mut languages, "python", scan.saw_python_source);
    insert_language(&mut languages, "cpp", scan.has_cpp());
    insert_language(&mut languages, "c", scan.has_c());
    insert_language(&mut languages, "rust", scan.has_rust());
    insert_language(&mut languages, "csharp", scan.has_csharp());
    insert_language(&mut languages, "go", scan.has_go());
    insert_language(&mut languages, "kotlin", scan.saw_kotlin_source);
    insert_language(&mut languages, "stub", scan.saw_stub_source);
    languages.into_iter().collect()
}

fn insert_language(languages: &mut BTreeSet<String>, name: &str, present: bool) {
    if present {
        languages.insert(name.to_string());
    }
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
    saw_csharp_source: bool,
    saw_dotnet_project: bool,
    saw_go_source: bool,
    saw_kotlin_source: bool,
    saw_stub_source: bool,
    saw_tsconfig: bool,
}

impl ProjectScan {
    fn has_java(&self) -> bool {
        self.saw_java_source
            || self.build_files.contains("pom.xml")
            || (!self.saw_kotlin_source
                && (self.build_files.contains("build.gradle")
                    || self.build_files.contains("build.gradle.kts")))
    }

    fn has_typescript(&self) -> bool {
        self.saw_typescript_source || self.saw_tsconfig
    }

    fn has_javascript(&self) -> bool {
        self.saw_javascript_source
            || (self.build_files.contains("package.json")
                && !self.saw_typescript_source
                && !self.saw_tsconfig)
    }

    fn has_c(&self) -> bool {
        self.saw_c_source || (self.saw_c_header && !self.saw_cpp_source)
    }

    fn has_cpp(&self) -> bool {
        self.saw_cpp_source
            || (self.build_files.contains("CMakeLists.txt")
                && !self.saw_c_source
                && !self.saw_cpp_source)
    }

    fn has_rust(&self) -> bool {
        self.saw_rust_source || self.build_files.contains("Cargo.toml")
    }

    fn has_go(&self) -> bool {
        self.saw_go_source || self.build_files.contains("go.mod")
    }

    fn has_csharp(&self) -> bool {
        self.saw_csharp_source || self.saw_dotnet_project
    }
}

fn scan_project(project_root: &Path) -> ProjectScan {
    let mut scan = ProjectScan::default();
    if !project_root.exists() {
        return scan;
    }

    let walker = WalkDir::new(project_root)
        .into_iter()
        .filter_entry(keep_scan_entry);

    for entry in walker.filter_map(Result::ok) {
        record_scan_entry(&mut scan, &entry);
    }
    scan
}

fn keep_scan_entry(entry: &walkdir::DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    if !entry.file_type().is_dir() {
        return true;
    }
    let name = entry.file_name().to_string_lossy();
    !SKIP_DIRS.contains(&name.as_ref())
}

fn record_scan_entry(scan: &mut ProjectScan, entry: &walkdir::DirEntry) {
    if !entry.file_type().is_file() {
        return;
    }
    let name = entry.file_name().to_string_lossy();
    record_build_file(scan, name.as_ref());
    record_source_extension(scan, entry.path());
}

fn record_build_file(scan: &mut ProjectScan, name: &str) {
    if BUILD_FILES.contains(&name) {
        scan.build_files.insert(name.to_string());
    }
    if is_dotnet_project_file(name) {
        scan.saw_dotnet_project = true;
        scan.build_files.insert(name.to_string());
    }
    if name == "tsconfig.json" {
        scan.saw_tsconfig = true;
    }
}

fn record_source_extension(scan: &mut ProjectScan, path: &Path) {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "java" => scan.saw_java_source = true,
        "ts" | "tsx" | "mts" | "cts" | "vue" | "svelte" => scan.saw_typescript_source = true,
        "js" | "jsx" | "mjs" | "cjs" => scan.saw_javascript_source = true,
        "py" => scan.saw_python_source = true,
        "c" => scan.saw_c_source = true,
        "h" => scan.saw_c_header = true,
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => scan.saw_cpp_source = true,
        "rs" => scan.saw_rust_source = true,
        "cs" => scan.saw_csharp_source = true,
        "go" => scan.saw_go_source = true,
        "kt" => scan.saw_kotlin_source = true,
        "stub" => scan.saw_stub_source = true,
        _ => {}
    }
}

fn is_dotnet_project_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".csproj") || lower.ends_with(".sln") || lower.ends_with(".slnx")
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
    yaml.push_str(&format!("# yaml-language-server: $schema={SCHEMA_URL}\n"));
    yaml.push_str("version: 1\n");
    yaml.push_str(&format!("roots: [{}]\n", format_roots(&roots)));
    yaml.push_str("severity: warn\n");
    yaml.push_str("exclude:\n");
    yaml.push_str("  - \"**/node_modules/**\"\n");
    yaml.push_str("  - \"**/target/**\"\n");
    yaml.push_str("  - \"**/build/**\"\n");
    yaml.push_str("  - \"**/dist/**\"\n");
    yaml.push_str("  - \"**/bin/**\"\n");
    yaml.push_str("  - \"**/obj/**\"\n");
    yaml.push_str("  - \"**/.venv/**\"\n");
    yaml.push_str("  - \"**/venv/**\"\n");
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

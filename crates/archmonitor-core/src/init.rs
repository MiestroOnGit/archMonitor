use crate::config::{config_in, ConfigFormat};
use crate::init_config::{render_config, Detected};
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
    /// The format of the config to write.
    pub format: ConfigFormat,
}

#[derive(Clone, Debug, Default)]
pub struct InitResult {
    pub written: Vec<PathBuf>,
    pub detected_languages: Vec<String>,
    pub detected_build_files: Vec<String>,
}

pub fn init_project(options: &InitOptions) -> Result<InitResult, InitError> {
    let root = &options.project_root;
    if let Some((existing, _)) = config_in(root) {
        return Err(InitError::AlreadyInitialized(existing));
    }

    let detected_languages = detect_languages(root);
    let detected_build_files = detect_build_files(root);
    let detected = Detected {
        roots: &detect_roots(root),
        languages: &detected_languages,
        build_files: &detected_build_files,
    };
    let config_path = root.join(options.format.file_name());
    write_file(&config_path, &render_config(options.format, &detected))?;

    let exclude_path = root.join("archmonitor.exclude");
    if !exclude_path.exists() {
        write_file(&exclude_path, EXCLUDE_FILE)?;
    }

    let mut written = vec![config_path];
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

fn write_file(path: &Path, contents: &str) -> Result<(), InitError> {
    fs::write(path, contents).map_err(|source| InitError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn detect_roots(root: &Path) -> Vec<String> {
    if root.join("src").is_dir() {
        vec!["src".into()]
    } else {
        vec![".".into()]
    }
}

const EXCLUDE_FILE: &str = "\
# One glob or concrete path per line.
# Blank lines and comments are ignored.
# Use this file for long legacy exclude lists.
#
# **/legacy/**
";

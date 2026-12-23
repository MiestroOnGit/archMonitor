use archmonitor_core::{discover_files, load_config, Excluded};
use archmonitor_plugin_api::{
    ExtractContext, FrontendError, LanguageFacts, LanguageFrontend, LanguageId, SourceFile,
};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

struct FakeFrontend {
    id: &'static str,
    extensions: &'static [&'static str],
}

impl LanguageFrontend for FakeFrontend {
    fn id(&self) -> LanguageId {
        LanguageId::new(self.id)
    }

    fn file_extensions(&self) -> &[&str] {
        self.extensions
    }

    fn extract(
        &self,
        _cx: &ExtractContext,
        _files: &[SourceFile],
    ) -> Result<LanguageFacts, FrontendError> {
        Ok(LanguageFacts::new(LanguageId::new(self.id)))
    }
}

fn all_frontends() -> Vec<FakeFrontend> {
    vec![
        FakeFrontend {
            id: "java",
            extensions: &["java"],
        },
        FakeFrontend {
            id: "typescript",
            extensions: &["ts", "tsx"],
        },
        FakeFrontend {
            id: "javascript",
            extensions: &["js", "jsx", "mjs", "cjs"],
        },
        FakeFrontend {
            id: "python",
            extensions: &["py"],
        },
        FakeFrontend {
            id: "c",
            extensions: &["c", "h"],
        },
        FakeFrontend {
            id: "cpp",
            extensions: &["cc", "cpp", "cxx", "hpp", "hh", "hxx", "h"],
        },
        FakeFrontend {
            id: "rust",
            extensions: &["rs"],
        },
        FakeFrontend {
            id: "csharp",
            extensions: &["cs"],
        },
        FakeFrontend {
            id: "stub",
            extensions: &["stub"],
        },
    ]
}

fn write(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, contents).unwrap();
}

fn discover(dir: &TempDir) -> archmonitor_core::DiscoveryResult {
    let loaded = load_config(dir.path(), None).unwrap();
    let owned = all_frontends();
    let refs: Vec<&dyn LanguageFrontend> =
        owned.iter().map(|f| f as &dyn LanguageFrontend).collect();
    discover_files(dir.path(), &loaded, &refs).unwrap()
}

fn language_of<'a>(result: &'a archmonitor_core::DiscoveryResult, relative: &str) -> &'a str {
    result
        .files
        .iter()
        .find(|file| file.relative_path == Path::new(relative))
        .unwrap_or_else(|| panic!("missing {relative}"))
        .language
        .as_str()
}

#[test]
fn assigns_each_file_to_one_language_by_extension() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "archmonitor.yaml", "version: 1\nexclude: []\n");
    write(dir.path(), "src/Main.java", "class Main {}");
    write(dir.path(), "src/app.ts", "export {}");
    write(dir.path(), "src/view.tsx", "export {}");
    write(dir.path(), "src/app.js", "export {}");
    write(dir.path(), "src/mod.py", "x = 1");
    write(dir.path(), "src/lib.rs", "fn main() {}");
    write(dir.path(), "src/App.cs", "class App {}");
    write(dir.path(), "src/a.stub", "stub");
    write(dir.path(), "src/only.c", "int x;");

    let result = discover(&dir);
    assert_eq!(language_of(&result, "src/Main.java"), "java");
    assert_eq!(language_of(&result, "src/app.ts"), "typescript");
    assert_eq!(language_of(&result, "src/view.tsx"), "typescript");
    assert_eq!(language_of(&result, "src/app.js"), "javascript");
    assert_eq!(language_of(&result, "src/mod.py"), "python");
    assert_eq!(language_of(&result, "src/lib.rs"), "rust");
    assert_eq!(language_of(&result, "src/App.cs"), "csharp");
    assert_eq!(language_of(&result, "src/a.stub"), "stub");
    assert_eq!(language_of(&result, "src/only.c"), "c");
}

#[test]
fn header_is_cpp_when_cpp_source_exists_otherwise_c() {
    let c_only = TempDir::new().unwrap();
    write(c_only.path(), "archmonitor.yaml", "version: 1\n");
    write(c_only.path(), "src/only.c", "int x;");
    write(c_only.path(), "src/only.h", "int x;");
    let c_result = discover(&c_only);
    assert_eq!(language_of(&c_result, "src/only.h"), "c");

    let cpp = TempDir::new().unwrap();
    write(cpp.path(), "archmonitor.yaml", "version: 1\n");
    write(cpp.path(), "src/lib.cpp", "int x;");
    write(cpp.path(), "src/lib.h", "int x;");
    let cpp_result = discover(&cpp);
    assert_eq!(language_of(&cpp_result, "src/lib.h"), "cpp");
    assert_eq!(language_of(&cpp_result, "src/lib.cpp"), "cpp");
}

#[test]
fn omitted_roots_walk_project_root_and_default_excludes_apply() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "archmonitor.yaml", "version: 1\n");
    write(dir.path(), "src/Main.java", "class Main {}");
    write(dir.path(), "node_modules/pkg/index.js", "export {}");
    write(dir.path(), "target/debug/skip.rs", "fn main() {}");
    write(dir.path(), "src/bin/tool.rs", "fn main() {}");
    write(dir.path(), "src/obj/Generated.cs", "class Generated {}");
    let result = discover(&dir);
    assert!(result
        .files
        .iter()
        .any(|file| file.relative_path == Path::new("src/Main.java")));
    // Cargo keeps sources in `src/bin`.
    assert_eq!(language_of(&result, "src/bin/tool.rs"), "rust");
    assert!(!result.files.iter().any(|file| file
        .relative_path
        .to_string_lossy()
        .contains("node_modules")));
    assert!(!result
        .files
        .iter()
        .any(|file| file.relative_path.to_string_lossy().contains("target")));
    assert!(!result
        .files
        .iter()
        .any(|file| file.relative_path.to_string_lossy().contains("/obj/")));
}

#[test]
fn inline_exclude_and_exclude_from_skip_files() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "archmonitor.yaml",
        "version: 1\nexclude: [\"**/generated/**\"]\nexclude_from: archmonitor.exclude\n",
    );
    write(
        dir.path(),
        "archmonitor.exclude",
        "# legacy\n\nsrc/legacy/Old.java\n",
    );
    write(dir.path(), "src/Main.java", "class Main {}");
    write(dir.path(), "src/generated/Skip.java", "class Skip {}");
    write(dir.path(), "src/legacy/Old.java", "class Old {}");
    write(dir.path(), "src/legacy/Keep.java", "class Keep {}");

    let result = discover(&dir);
    let paths: Vec<_> = result
        .files
        .iter()
        .map(|file| file.relative_path.to_string_lossy().replace('\\', "/"))
        .collect();
    assert!(paths.iter().any(|p| p == "src/Main.java"));
    assert!(paths.iter().any(|p| p == "src/legacy/Keep.java"));
    assert!(!paths.iter().any(|p| p.contains("generated")));
    assert!(!paths.iter().any(|p| p == "src/legacy/Old.java"));
    assert!(result
        .excluded
        .files
        .iter()
        .any(|path| path == Path::new("src/legacy/Old.java")));
}

#[test]
fn excluded_holds_the_directories_and_the_source_files_outside_them() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "archmonitor.yaml",
        "version: 1\nexclude_from: archmonitor.exclude\n",
    );
    let patterns = "src/legacy\n**/*.gen.java\nsrc/notes.txt\n";
    write(dir.path(), "archmonitor.exclude", patterns);
    write(dir.path(), "src/Main.java", "class Main {}");
    write(dir.path(), "src/Model.gen.java", "class Model {}");
    write(dir.path(), "src/notes.txt", "no source file");
    write(dir.path(), "src/legacy/Old.java", "class Old {}");
    write(dir.path(), "node_modules/pkg/lib/index.js", "export {}");

    let expected = Excluded {
        // The walk does not enter them, so their files stay unknown.
        directories: ["node_modules", "src/legacy"].map(PathBuf::from).to_vec(),
        files: vec![PathBuf::from("src/Model.gen.java")],
        // Only `node_modules` is the work of the default excludes.
        default_directories: 1,
        default_files: 0,
    };
    assert_eq!(discover(&dir).excluded, expected);
}

#[test]
fn long_exclude_from_file_skips_listed_paths() {
    let dir = TempDir::new().unwrap();
    write(
        dir.path(),
        "archmonitor.yaml",
        "version: 1\nexclude_from: archmonitor.exclude\n",
    );
    write(dir.path(), "src/Keep.java", "class Keep {}");
    let mut exclude = String::new();
    for i in 0..400 {
        let relative = format!("src/legacy/File{i}.java");
        write(dir.path(), &relative, "class F {}");
        exclude.push_str(&relative);
        exclude.push('\n');
    }
    write(dir.path(), "archmonitor.exclude", &exclude);

    let result = discover(&dir);
    assert_eq!(result.files.len(), 1);
    assert_eq!(result.files[0].relative_path, Path::new("src/Keep.java"));
}

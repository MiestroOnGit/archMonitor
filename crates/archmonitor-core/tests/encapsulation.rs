use archmonitor_core::{
    classify_visibility, load_config, resolve_policy, GraphPackage, Visibility,
};
use archmonitor_plugin_api::{LanguageId, PackageId};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::TempDir;

fn load_yaml(yaml: &str) -> (TempDir, archmonitor_core::LoadedConfig) {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("archmonitor.yaml"), yaml).unwrap();
    let loaded = load_config(dir.path(), None).unwrap();
    (dir, loaded)
}

fn package(language: LanguageId, path: &str, files: &[&str]) -> GraphPackage {
    let name = Path::new(path)
        .file_stem()
        .or_else(|| Path::new(path).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or(path)
        .to_string();
    GraphPackage {
        id: PackageId::new(&language, path),
        name,
        language,
        path: PathBuf::from(path),
        parent: None,
        children: Vec::new(),
        files: files.iter().map(PathBuf::from).collect(),
    }
}

#[test]
fn default_internal_and_impl_names_match_segments_and_stems() {
    let (_dir, loaded) = load_yaml("version: 1\n");
    let policy = resolve_policy(&loaded, &LanguageId::java(), Path::new("src/internal"));
    assert_eq!(
        policy.encapsulation.internal_names,
        vec!["internal".to_string(), "impl".to_string()]
    );

    let internal = package(
        LanguageId::java(),
        "src/internal",
        &["src/internal/Hidden.java"],
    );
    assert_eq!(
        classify_visibility(&internal, &policy.encapsulation),
        Visibility::Internal
    );

    let impl_pkg = package(LanguageId::java(), "src/impl", &["src/impl/Repo.java"]);
    assert_eq!(
        classify_visibility(&impl_pkg, &policy.encapsulation),
        Visibility::Internal
    );
}

#[test]
fn detail_matches_stem_and_not_order_detail() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
encapsulation:
  internal_names: [detail]
"#,
    );
    let policy = resolve_policy(&loaded, &LanguageId::rust(), Path::new("src/detail.rs"));

    let detail = package(LanguageId::java(), "src/detail.rs", &["src/detail.rs"]);
    assert_eq!(
        classify_visibility(&detail, &policy.encapsulation),
        Visibility::Internal
    );

    let order_detail = package(
        LanguageId::java(),
        "src/OrderDetail.rs",
        &["src/OrderDetail.rs"],
    );
    assert_eq!(
        classify_visibility(&order_detail, &policy.encapsulation),
        Visibility::FullyPublic
    );
}

#[test]
fn package_without_entry_point_is_fully_public() {
    let (_dir, loaded) = load_yaml("version: 1\n");
    let policy = resolve_policy(&loaded, &LanguageId::java(), Path::new("com/example"));
    let java = package(
        LanguageId::java(),
        "src/main/java/com/example",
        &["src/main/java/com/example/Order.java"],
    );
    assert_eq!(
        classify_visibility(&java, &policy.encapsulation),
        Visibility::FullyPublic
    );

    let csharp_policy = resolve_policy(&loaded, &LanguageId::csharp(), Path::new("Com/Example"));
    assert!(csharp_policy
        .encapsulation
        .public_entries
        .get("csharp")
        .map(|entries| entries.is_empty())
        .unwrap_or(true));
    let csharp = package(
        LanguageId::csharp(),
        "src/Com/Example",
        &["src/Com/Example/Order.cs"],
    );
    assert_eq!(
        classify_visibility(&csharp, &csharp_policy.encapsulation),
        Visibility::FullyPublic
    );
}

#[test]
fn typescript_index_is_public_and_other_modules_are_internal() {
    let (_dir, loaded) = load_yaml("version: 1\n");
    let policy = resolve_policy(&loaded, &LanguageId::typescript(), Path::new("src/api"));
    assert!(policy
        .encapsulation
        .public_entries
        .get("typescript")
        .unwrap()
        .iter()
        .any(|entry| entry == "index.ts"));

    let public_pkg = package(
        LanguageId::typescript(),
        "src/api",
        &["src/api/index.ts", "src/api/client.ts"],
    );
    assert_eq!(
        classify_visibility(&public_pkg, &policy.encapsulation),
        Visibility::Public
    );

    let no_entry = package(
        LanguageId::typescript(),
        "src/api/client.ts",
        &["src/api/client.ts"],
    );
    assert_eq!(
        classify_visibility(&no_entry, &policy.encapsulation),
        Visibility::FullyPublic
    );
}

#[test]
fn language_override_replaces_internal_names() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
encapsulation:
  internal_names: [internal, impl]
overrides:
  - languages: [java]
    encapsulation:
      internal_names: [internal, spi, hidden]
"#,
    );
    let java = resolve_policy(&loaded, &LanguageId::java(), Path::new("src/spi"));
    assert_eq!(
        java.encapsulation.internal_names,
        vec![
            "internal".to_string(),
            "spi".to_string(),
            "hidden".to_string()
        ]
    );
    let hidden = package(LanguageId::java(), "src/hidden", &["src/hidden/X.java"]);
    assert_eq!(
        classify_visibility(&hidden, &java.encapsulation),
        Visibility::Internal
    );

    let ts = resolve_policy(&loaded, &LanguageId::typescript(), Path::new("src/spi"));
    assert_eq!(
        ts.encapsulation.internal_names,
        vec!["internal".to_string(), "impl".to_string()]
    );
}

#[test]
fn path_override_replaces_public_entries() {
    let (_dir, loaded) = load_yaml(
        r#"
version: 1
encapsulation:
  public_entries:
    typescript: [index.ts, index.tsx, api.ts]
    rust: [lib.rs, mod.rs]
overrides:
  - paths: ["frontend/**"]
    encapsulation:
      public_entries:
        typescript: [index.ts, public.ts]
"#,
    );

    let backend = resolve_policy(
        &loaded,
        &LanguageId::typescript(),
        Path::new("backend/src/api.ts"),
    );
    assert_eq!(
        backend
            .encapsulation
            .public_entries
            .get("typescript")
            .unwrap(),
        &vec![
            "index.ts".to_string(),
            "index.tsx".to_string(),
            "api.ts".to_string()
        ]
    );

    let frontend = resolve_policy(
        &loaded,
        &LanguageId::typescript(),
        Path::new("frontend/src/public.ts"),
    );
    assert_eq!(
        frontend
            .encapsulation
            .public_entries
            .get("typescript")
            .unwrap(),
        &vec!["index.ts".to_string(), "public.ts".to_string()]
    );

    let rust = resolve_policy(&loaded, &LanguageId::rust(), Path::new("src/lib.rs"));
    assert_eq!(
        rust.encapsulation.public_entries.get("rust").unwrap(),
        &vec!["lib.rs".to_string(), "mod.rs".to_string()]
    );
}

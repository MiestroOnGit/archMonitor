//! Manifest rules run without a build and do not change source counts.
use assert_cmd::cargo::cargo_bin_cmd;
use serde_json::{json, Value};
use std::fs;
use tempfile::TempDir;

fn write(dir: &TempDir, path: &str, contents: &str) {
    let path = dir.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}
fn project(config: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.yaml",
        &format!("version: 1\nseverity: error\n{config}"),
    );
    dir
}
fn output(dir: &TempDir, args: &[&str], code: i32) -> Value {
    let checked = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(args)
        .assert()
        .code(code);
    serde_json::from_slice(&checked.get_output().stdout).unwrap()
}
fn check(dir: &TempDir, code: i32) -> Value {
    output(
        dir,
        &["check", "--format", "json", "--fail-on", "warn"],
        code,
    )
}
fn cargo(dir: &TempDir, path: &str, deps: &str) {
    write(
        dir,
        &format!("{path}/Cargo.toml"),
        &format!("[package]\nname='{path}'\nversion='1.0.0'\n{deps}"),
    );
    write(dir, &format!("{path}/src/lib.rs"), "pub fn run() {}\n");
}

#[test]
fn cargo_manifest_references_use_the_declaring_line_and_real_name() {
    let dir = project(
        r#"
build_configurations:
  win: {target_os: windows}
  linux: {target_os: linux}
build_rules:
  forbidden_dependencies:
    forbidden:
      - {from: app, to: db}
      - {from: app, external: forbidden}
"#,
    );
    write(
        &dir,
        "Cargo.toml",
        r#"[workspace]
members=["app","db"]
[workspace.dependencies]
alias={package="db",path="db"}
"#,
    );
    cargo(&dir, "db", "");
    cargo(
        &dir,
        "app",
        r#"[target.'cfg(unix)'.dependencies]
alias.workspace=true
[dev-dependencies]
test={package="forbidden",version="1"}
[build-dependencies]
gen={package="forbidden",version="1"}
"#,
    );
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 2, "{report}");
    let ban = found.iter().find(|f| f["line"] == 5).unwrap();
    assert_eq!(ban["builds"], json!(["linux"]));
    assert_eq!(ban["file"], "app/Cargo.toml");
    assert_eq!(ban["rule_id"], "forbidden_dependencies");
    assert_eq!(ban["related"][0]["line"], 5);
    assert!(found.iter().any(|f| f["line"] == 9));
    let graph = output(&dir, &["graph"], 0);
    assert_eq!(graph["edges"], json!([]));
    assert_eq!(
        graph["build_modules"][0]["owners"],
        json!(["app/src/lib.rs"])
    );
    let deps = &graph["build_modules"][0]["references"];
    assert_eq!(deps[0]["target"], "db/Cargo.toml");
    assert_eq!(deps[1]["kind"], "dev");
    assert_eq!(deps[2]["kind"], "build");
    cargo(&dir, "app", "");
    check(&dir, 0);
    cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["allows", "app/Cargo.toml", "db/Cargo.toml"])
        .assert()
        .code(1);
}

#[test]
fn project_rules_do_not_change_source_counts() {
    let dir = project(
        r#"
rules: {max_package_fan_out: 0, no_package_cycles: true}
build_rules:
  no_package_cycles: true
  max_package_fan_out: 1
  package_dependency_direction:
    may_depend_on: {app: [db]}
"#,
    );
    cargo(
        &dir,
        "app",
        "[dependencies]\ndb={path='../db'}\nui={path='../ui'}\n",
    );
    cargo(&dir, "db", "[dependencies]\napp={path='../app'}\n");
    cargo(&dir, "ui", "");
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 3, "{report}");
    for id in [
        "no_package_cycles",
        "max_package_fan_out",
        "package_dependency_direction",
    ] {
        let item = found.iter().find(|f| f["rule_id"] == id).unwrap();
        assert!(item["line"].is_number());
        assert!(!item["related"].as_array().unwrap().is_empty());
    }
    assert_eq!(report["files_checked"], 3);
    cargo(&dir, "app", "");
    check(&dir, 0);
}

#[test]
fn incompatible_targets_and_unknown_expressions_do_not_fail() {
    let dir = project("build_rules: {no_package_cycles: true}");
    cargo(
        &dir,
        "app",
        "[target.'cfg(windows)'.dependencies]\ndb={path='../db'}\n",
    );
    cargo(
        &dir,
        "db",
        "[target.'cfg(unix)'.dependencies]\napp={path='../app'}\n",
    );
    check(&dir, 0);
    cargo(
        &dir,
        "db",
        "[target.'cfg(compiler(1))'.dependencies]\napp={path='../app'}\n",
    );
    let report = check(&dir, 0);
    assert!(report["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap().contains("db/Cargo.toml:5")));
    cargo(
        &dir,
        "db",
        "[target.'cfg(windows)'.dependencies]\napp={path='../app'}\n",
    );
    check(&dir, 1);
}

#[test]
fn invalid_build_rule_is_a_configuration_error() {
    let dir = project("build_rules: {max_lines_per_file: 1}");
    cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .arg("check")
        .assert()
        .code(2);
}

#[test]
fn toml_policy_and_ignored_declaration_work_without_source() {
    let dir = TempDir::new().unwrap();
    write(
        &dir,
        "archmonitor.toml",
        r#"version=1
severity="error"
[build_rules.forbidden_dependencies]
skip_tests=false
forbidden=[{from="app", external="vendor"}]
"#,
    );
    let active = cargo_bin_cmd!("archmonitor")
        .current_dir(dir.path())
        .args(["rules", "--active"])
        .assert()
        .success();
    let settings = String::from_utf8_lossy(&active.get_output().stdout);
    assert!(
        settings.starts_with("build_rules\nerror forbidden_dependencies"),
        "{settings}"
    );
    let path = "app/Cargo.toml";
    let manifest = "[package]\nname='app'\n[dev-dependencies]\n";
    write(&dir, path, &format!("{manifest}vendor='1'\n"));
    let report = check(&dir, 1);
    assert_eq!(report["findings"][0]["line"], 4);
    write(
        &dir,
        path,
        &format!(
            "{manifest}# archmonitor:ignore forbidden_dependencies -- test only\nvendor='1'\n"
        ),
    );
    check(&dir, 0);
}

#[test]
fn csproj_identity_is_independent_of_namespace() {
    let dir = project(
        r#"
build_configurations:
  shipping: {configuration: Release}
  debug: {configuration: Debug}
rules:
  max_package_fan_out: 0
build_rules:
  forbidden_dependencies:
    forbidden: [{from: A/A.csproj, to: B/B.csproj}]
"#,
    );
    let project = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup><RootNamespace>Shared</RootNamespace></PropertyGroup>
  <ItemGroup Condition="'$(Configuration)' == 'release'">
    <ProjectReference Include="..\B\B.csproj" />
    <Compile Remove="Generated/**/*.cs"/>
    <Compile Include="../common/*.cs" Exclude="../common/Skip.cs"/>
  </ItemGroup>
  <ItemGroup><Compile Remove="Always.cs"/></ItemGroup>
</Project>"#;
    write(&dir, "A/A.csproj", project);
    write(
        &dir,
        "B/B.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup><EnableDefaultCompileItems>false</EnableDefaultCompileItems></PropertyGroup>
<ItemGroup><Compile Include="B.cs"/></ItemGroup>
</Project>"#,
    );
    write(&dir, "A/A.cs", "namespace Shared {class Client{}}");
    write(&dir, "B/B.cs", "namespace Shared {class Service{}}");
    for name in [
        "A/Always.cs",
        "A/Generated/G.cs",
        "common/Util.cs",
        "common/Skip.cs",
        "B/Unused.cs",
    ] {
        write(&dir, name, "namespace Shared {}");
    }
    let report = check(&dir, 1);
    let found = report["findings"].as_array().unwrap();
    assert_eq!(found.len(), 1, "{report}");
    assert_eq!(found[0]["file"], "A/A.csproj");
    assert_eq!(found[0]["line"], 4);
    assert_eq!(found[0]["builds"], json!(["shipping"]));
    let graph = output(&dir, &["graph"], 0);
    assert_eq!(graph["packages"].as_array().unwrap().len(), 1);
    let modules = &graph["build_modules"];
    assert_eq!(modules[0]["root_namespace"], "Shared");
    assert_eq!(
        modules[0]["owners"],
        json!(["A/A.cs", "A/Generated/G.cs", "common/Util.cs"])
    );
    assert_eq!(modules[1]["owners"], json!(["B/B.cs"]));
    write(&dir, "A/A.csproj", &project.replace("release", "other"));
    check(&dir, 0);
}

#[test]
fn csproj_cycle_must_be_possible_in_one_configuration() {
    let dir = project("build_rules: {no_package_cycles: true}");
    let reference = |target: &str, test: &str| {
        format!(
            r#"<Project>
<ItemGroup><ProjectReference Include="{target}.csproj" Condition="{test}"/></ItemGroup>
</Project>"#
        )
    };
    let release = "'$(Configuration)'=='Release'";
    write(&dir, "A.csproj", &reference("B", release));
    write(
        &dir,
        "B.csproj",
        &reference("A", "'$(Configuration)'=='Debug'"),
    );
    check(&dir, 0);
    write(&dir, "B.csproj", &reference("A", "Exists('generated.cs')"));
    let report = check(&dir, 0);
    assert!(report["notes"]
        .as_array()
        .unwrap()
        .iter()
        .any(|n| n.as_str().unwrap().contains("B.csproj:2")));
    write(&dir, "B.csproj", &reference("A", release));
    let report = check(&dir, 1);
    assert_eq!(report["findings"][0]["rule_id"], "no_package_cycles");
    assert_eq!(
        report["findings"][0]["related"].as_array().unwrap().len(),
        2
    );
    write(
        &dir,
        "B.csproj",
        r#"<Project><ItemGroup>
<ProjectReference Include="A.csproj"/>
<ProjectReference Remove="A.csproj"/>
</ItemGroup></Project>"#,
    );
    check(&dir, 0);
}

#[test]
fn folder_layout_uses_project_ownership_and_literal_root_namespace() {
    let dir = project("rules: {namespace_matches_folders: true}");
    write(
        &dir,
        "Shop/Orders.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup><RootNamespace>Business</RootNamespace></PropertyGroup>
<ItemGroup><Compile Remove="Old.cs"/></ItemGroup>
</Project>"#,
    );
    write(&dir, "Shop/Old.cs", "namespace Invalid; class Old {}");
    write(&dir, "Loose.cs", "namespace Outside; class Loose {}");
    let file = "Shop/Data/View.cs";
    write(&dir, file, "using System;\nnamespace Wrong;\nclass View {}");
    let report = check(&dir, 1);
    let items = report["findings"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{report}");
    assert_eq!(items[0]["rule_id"], "namespace_matches_folders");
    assert_eq!(items[0]["file"], file);
    assert_eq!(items[0]["line"], 2);
    assert_eq!(items[0]["related"][0]["file"], "Shop/Orders.csproj");
    assert!(items[0]["message"]
        .as_str()
        .unwrap()
        .contains("Business.Data"));
    write(
        &dir,
        file,
        "namespace Business { namespace Data { class View {} } }",
    );
    check(&dir, 0);
    write(&dir, file, "namespace Business.Data; class View {}");
    check(&dir, 0);
}

#[test]
fn namespace_layout_checks_only_matching_builds_and_skips_dynamic_properties() {
    let dir=project("build_configurations:\n  debug: {configuration: Debug, symbols: [DEBUG]}\n  release: {configuration: Release}\nrules: {namespace_matches_folders: true}");
    let manifest = r#"<Project Sdk="Microsoft.NET.Sdk"><ItemGroup>
<Compile Remove="View.cs" Condition="'$(Configuration)' == 'Debug'" />
</ItemGroup></Project>"#;
    write(&dir, "Orders.csproj", manifest);
    let source = "#if DEBUG\nnamespace Other;\n#else\nnamespace Orders;\n#endif\nclass View {}";
    write(&dir, "View.cs", source);
    check(&dir, 0);
    write(&dir, "View.cs", &source.replace("Orders", "Wrong"));
    let report = check(&dir, 1);
    assert_eq!(
        report["findings"][0]["builds"],
        json!(["release"]),
        "{report}"
    );
    write(
        &dir,
        "Orders.csproj",
        r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><RootNamespace>$(Product)</RootNamespace></PropertyGroup></Project>"#,
    );
    assert!(check(&dir, 0)["notes"]
        .to_string()
        .contains("RootNamespace"));
}

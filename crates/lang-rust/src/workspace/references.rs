//! Read dependency keys with their original TOML spans. A workspace dependency
//! gets its path from the workspace but its declaration site from the member.
use crate::paths::build::predicate;
use archmonitor_plugin_api::{
    manifest_path, slash_path, BuildModule, BuildReference, Condition, LanguageId, SourceFile,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toml::{Spanned, Value};

type Table = BTreeMap<Spanned<String>, Value>;
type Inputs<'a> = BTreeMap<&'a Path, (&'a SourceFile, Tables)>;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Tables {
    package: Option<Value>,
    workspace: Option<Value>,
    dependencies: Table,
    #[serde(alias = "build_dependencies")]
    build_dependencies: Table,
    #[serde(alias = "dev_dependencies")]
    dev_dependencies: Table,
    target: BTreeMap<String, Tables>,
}

pub(crate) fn read(
    manifests: &[SourceFile],
    files: &[SourceFile],
    notes: &mut Vec<String>,
) -> Vec<BuildModule> {
    let mut inputs = Inputs::new();
    for file in manifests {
        let path = file.relative_path.as_path();
        if !path.file_name().is_some_and(|n| n == "Cargo.toml") {
            continue;
        }
        match toml::from_str::<Tables>(&file.contents) {
            Ok(tables) => {
                inputs.insert(path, (file, tables));
            }
            Err(err) => notes.push(format!(
                "{}: could not read Cargo dependencies: {err}",
                path.display()
            )),
        }
    }
    let mut modules = Vec::new();
    for (path, (file, tables)) in &inputs {
        let Some(package) = &tables.package else {
            continue;
        };
        let Some(name) = package.get("name").and_then(Value::as_str) else {
            continue;
        };
        let inherited = workspace(path, package, &inputs);
        let mut module = BuildModule {
            manifest: path.to_path_buf(),
            name: name.to_string(),
            owners: owners(path, files, &inputs),
            references: Vec::new(),
            root_namespace: None,
            owner_conditions: Default::default(),
        };
        gather(
            &mut module,
            file,
            tables,
            inherited,
            Condition::always(true),
            notes,
        );
        for (name, items) in &tables.target {
            gather(&mut module, file, items, inherited, target(name), notes);
        }
        module.references.sort_by_key(|r| r.line);
        modules.push(module);
    }
    modules
}

fn owners(path: &Path, files: &[SourceFile], inputs: &Inputs<'_>) -> Vec<PathBuf> {
    files
        .iter()
        .filter(|f| f.language == LanguageId::rust())
        .filter_map(|f| {
            let file = &f.relative_path;
            let owner = file
                .ancestors()
                .skip(1)
                .map(|p| p.join("Cargo.toml"))
                .find(|p| inputs.contains_key(p.as_path()))?;
            (owner == path).then(|| file.clone())
        })
        .collect()
}

fn workspace<'a>(
    path: &Path,
    package: &Value,
    inputs: &'a Inputs<'_>,
) -> Option<(&'a Path, &'a Value)> {
    let get = |name: &Path| {
        let (key, (_, tables)) = inputs.get_key_value(name)?;
        Some((*key, tables.workspace.as_ref()?.get("dependencies")?))
    };
    if let Some(location) = package.get("workspace").and_then(Value::as_str) {
        return get(&manifest_path(path, location)?.join("Cargo.toml"));
    }
    path.ancestors()
        .skip(1)
        .find_map(|dir| get(&dir.join("Cargo.toml")))
}

fn reference(
    path: &Path,
    alias: &str,
    value: &Value,
    workspace: Option<(&Path, &Value)>,
    condition: &Condition,
) -> Result<BuildReference, String> {
    let inherited = value.get("workspace").and_then(Value::as_bool) == Some(true);
    let (root, spec) = if inherited {
        let (path, table) =
            workspace.ok_or_else(|| format!("missing workspace dependency {alias}"))?;
        (
            path,
            table
                .get(alias)
                .ok_or_else(|| format!("no workspace dependency named {alias}"))?,
        )
    } else {
        (path, value)
    };
    let name = spec
        .get("package")
        .and_then(Value::as_str)
        .unwrap_or(alias)
        .to_owned();
    let local = spec.get("path").and_then(Value::as_str);
    let target = local
        .map(|dir| {
            let path = manifest_path(root, dir)
                .ok_or_else(|| format!("dependency outside project: {dir}"))?;
            Ok::<_, String>(PathBuf::from(slash_path(&path.join("Cargo.toml"))))
        })
        .transpose()?;
    let mut condition = condition.clone();
    if value.get("optional").and_then(Value::as_bool) == Some(true) {
        condition = Condition::All(vec![condition, Condition::Flag(format!("feature:{alias}"))]);
    }
    Ok(BuildReference {
        line: 0,
        name,
        kind: String::new(),
        target,
        condition,
    })
}

fn target(name: &str) -> Condition {
    if let Some(expr) = name.strip_prefix("cfg(").and_then(|s| s.strip_suffix(')')) {
        return predicate(expr.trim(), 0);
    }
    let triple: Vec<_> = name.split('-').collect();
    let [arch, _, os, env @ ..] = triple.as_slice() else {
        return Condition::Unknown(name.into());
    };
    let os = if *os == "darwin" { "macos" } else { *os };
    let mut terms = vec![
        Condition::equals("target_os", os),
        Condition::equals("target_arch", arch),
    ];
    if let [env] = env {
        terms.push(Condition::equals("target_env", env));
    }
    Condition::All(terms)
}

fn gather(
    module: &mut BuildModule,
    file: &SourceFile,
    tables: &Tables,
    inherited: Option<(&Path, &Value)>,
    condition: Condition,
    notes: &mut Vec<String>,
) {
    let path = &module.manifest;
    let kinds = [
        ("normal", &tables.dependencies),
        ("dev", &tables.dev_dependencies),
        ("build", &tables.build_dependencies),
    ];
    for (kind, deps) in kinds {
        for (key, value) in deps {
            let start = key.span().start;
            let line = file.contents[..start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count() as u32
                + 1;
            let result = reference(path, key.get_ref(), value, inherited, &condition);
            if let Err(reason) = result.as_ref() {
                notes.push(format!("{}:{line}: {reason}", path.display()));
            }
            if let Ok(mut edge) = result {
                edge.line = line;
                edge.kind = kind.into();
                module.references.push(edge);
            }
        }
    }
}

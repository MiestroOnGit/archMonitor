//! The C++ grammar does not yet parse module declarations.
use archmonitor_plugin_api::{
    EdgeFact, LanguageFacts, LanguageId, PackageId, SourceFile, UnresolvedDependency,
};
use extract_common::{c_family::package_name_for_file, parse_source, walk_named};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(super) struct Modules {
    units: BTreeMap<String, Option<PathBuf>>,
    imports: Vec<(PathBuf, u32, String)>,
}

impl Modules {
    pub(super) fn read(files: &mut Cow<'_, [SourceFile]>) -> Self {
        let mut modules = Self::default();
        for i in 0..files.len() {
            if let Some(text) = modules.unit(&files[i]) {
                files.to_mut()[i].contents = text;
            }
        }
        modules
    }

    fn unit(&mut self, file: &SourceFile) -> Option<String> {
        let src = &file.contents;
        if !src.contains("import") && !src.contains("module") {
            return None;
        }
        let tree = parse_source(tree_sitter_cpp::LANGUAGE.into(), src).ok()?;
        let mut scan = src.clone();
        walk_named(tree.root_node(), &mut |node| {
            if matches!(
                node.kind(),
                "comment"
                    | "raw_string_literal"
                    | "string_literal"
                    | "preproc_def"
                    | "preproc_function_def"
            ) {
                blank(&mut scan, node.byte_range());
            }
        });
        let mut out = src.clone();
        let mut base = String::new();
        let mut offset = 0;
        let lines = scan.split_inclusive('\n').enumerate();
        let parts =
            lines.flat_map(|(i, line)| line.split_inclusive(';').map(move |part| (i, part)));
        for (i, part) in parts {
            let range = offset..offset + part.len();
            offset = range.end;
            let Some(statement) = part.trim().strip_suffix(';') else {
                continue;
            };
            if self.record(file, &mut base, i as u32 + 1, statement) {
                blank(&mut out, range);
            }
        }
        (out != *src).then_some(out)
    }

    fn record(&mut self, file: &SourceFile, base: &mut String, line: u32, statement: &str) -> bool {
        let mut words = statement.split_whitespace().peekable();
        let export = words.next_if_eq(&"export").is_some();
        let Some(kind @ ("module" | "import")) = words.next() else {
            return false;
        };
        let name = words.collect::<String>();
        if kind == "module" && matches!(name.as_str(), "" | ":private") {
            return true;
        }
        if name.is_empty() || !valid(&name) {
            return false;
        }
        if kind == "module" {
            *base = name.split(':').next().unwrap_or_default().to_string();
            if !export && !name.contains(':') {
                return true;
            }
            self.units
                .entry(name)
                .and_modify(|unit| *unit = None)
                .or_insert_with(|| Some(file.relative_path.clone()));
        } else {
            let target = if name.starts_with(':') {
                format!("{base}{name}")
            } else {
                name
            };
            self.imports
                .push((file.relative_path.clone(), line, target));
        }
        true
    }

    pub(super) fn resolve(self, facts: &mut LanguageFacts) {
        for (from_file, line, target) in self.imports {
            let from_package = package(&from_file);
            if let Some(Some(file)) = self.units.get(&target) {
                facts.edges.push(EdgeFact {
                    from_file,
                    from_package,
                    to_package: package(file),
                    to_file: Some(file.clone()),
                    line,
                    raw_target: target,
                    in_test: false,
                    type_only: false,
                });
            } else {
                facts.unresolved.push(UnresolvedDependency {
                    from_file,
                    from_package: Some(from_package),
                    line,
                    external: !self.units.contains_key(&target) && !target.contains(':'),
                    target,
                    in_test: false,
                });
            }
        }
    }
}

fn valid(name: &str) -> bool {
    let name = name.strip_prefix(':').unwrap_or(name);
    name.split(['.', ':']).all(|word| {
        word.starts_with(|c: char| c.is_alphabetic() || c == '_')
            && word.chars().all(|c| c.is_alphanumeric() || c == '_')
    })
}

fn package(file: &Path) -> PackageId {
    PackageId::new(&LanguageId::cpp(), &package_name_for_file(file))
}

fn blank(text: &mut String, range: std::ops::Range<usize>) {
    let spaces: String = text[range.clone()]
        .bytes()
        .map(|b| if b == b'\n' { '\n' } else { ' ' })
        .collect();
    text.replace_range(range, &spaces);
}

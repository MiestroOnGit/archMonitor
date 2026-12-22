//! Names that Java and Kotlin files of one project offer each other.

use archmonitor_plugin_api::{
    EdgeFact, ImplementationFact, LanguageFacts, LanguageId, PackageId, SourceFile, SupertypeFact,
    TypeFact, UnresolvedDependency,
};
use std::collections::HashMap;
use std::path::PathBuf;

/// Packages declared by files of the other JVM language.
pub struct JvmPeers {
    language: LanguageId,
    packages: HashMap<String, Vec<PathBuf>>,
}

impl JvmPeers {
    pub fn new(files: &[SourceFile], language: LanguageId) -> Self {
        let mut packages: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for file in files.iter().filter(|file| file.language == language) {
            let package = declared_package(&file.contents);
            let entry = packages.entry(package).or_default();
            entry.push(file.relative_path.clone());
        }
        Self { language, packages }
    }

    /// The edge for an import that names a package of the other language.
    ///
    /// Both languages may share one package. Such an import stays inside it, so
    /// it is dropped: `Some(None)` means resolved without an edge.
    pub fn resolve(&self, item: &UnresolvedDependency) -> Option<Option<EdgeFact>> {
        let (package, member) = self.split(item.target.trim_end_matches(".*"))?;
        let from_package = item.from_package.clone()?;
        let from_name = from_package.as_str().split_once(':')?.1;
        if from_name == package {
            return Some(None);
        }
        Some(Some(EdgeFact {
            to_package: PackageId::new(&self.language, package),
            to_file: self.file_named(package, member),
            from_package,
            from_file: item.from_file.clone(),
            line: item.line,
            raw_target: item.target.clone(),
            in_test: false,
            type_only: false,
        }))
    }

    /// The package and file of a class of the other language that code names in
    /// full. Only a name such as `com.shop.Table` counts: `store.open` is more
    /// likely a variable and its member.
    pub fn named_in_code(&self, name: &str) -> Option<(PackageId, Option<PathBuf>)> {
        let (package, member) = self.split(name)?;
        let is_class = member.starts_with(char::is_uppercase);
        (is_class && package.contains('.')).then(|| {
            let id = PackageId::new(&self.language, package);
            (id, self.file_named(package, member))
        })
    }

    /// Record a supertype. `own` is what this language found for it. The other
    /// language decides when it may declare a name that comes before that.
    pub fn record_supertype(
        &self,
        mut supertype: SupertypeFact,
        own: Option<&TypeFact>,
        facts: &mut LanguageFacts,
    ) {
        if let Some(own) = own {
            let names = &mut supertype.names;
            let known = names.iter().position(|name| *name == own.qualified_name);
            names.truncate(known.unwrap_or(0));
        }
        let is_shared = supertype.names.iter().any(|name| self.may_declare(name));
        match own {
            Some(own) if !is_shared => facts.implementations.push(ImplementationFact {
                implementor: supertype.implementor,
                contract: own.id.clone(),
                file: supertype.file,
                line: supertype.line,
            }),
            own if is_shared => {
                let own = own.map(|own| own.qualified_name.clone());
                supertype.names.extend(own);
                facts.supertypes.push(supertype);
            }
            _ => {}
        }
    }

    fn may_declare(&self, name: &str) -> bool {
        // Types without a package have an undotted name, unless they are nested.
        self.packages.contains_key("") || self.split(name).is_some()
    }

    /// Split a dotted name after its longest known package.
    fn split<'a>(&self, path: &'a str) -> Option<(&'a str, &'a str)> {
        let dots = path.rmatch_indices('.').map(|(dot, _)| dot);
        std::iter::once(path.len())
            .chain(dots)
            .map(|end| (&path[..end], path[end..].trim_start_matches('.')))
            .find(|(package, _)| self.packages.contains_key(*package))
    }

    /// A class usually has a file of its own name.
    fn file_named(&self, package: &str, member: &str) -> Option<PathBuf> {
        let class = member.split('.').next()?;
        let files = self.packages.get(package)?;
        files
            .iter()
            .find(|file| file.file_stem().is_some_and(|stem| stem == class))
            .cloned()
    }
}

/// The name in the package header, which only comments and file annotations may
/// precede. Backticks around a part, as in `` `in`.shop ``, are not part of it.
fn declared_package(source: &str) -> String {
    let mut rest = source.trim_start_matches('\u{feff}').trim_start();
    loop {
        rest = if rest.starts_with("/*") {
            let end = block_comment_length(rest);
            &rest[end..]
        } else if rest.starts_with("//") || rest.starts_with(['@', '#']) {
            rest.split_once('\n').map_or("", |(_, after)| after)
        } else {
            break;
        };
        rest = rest.trim_start();
    }
    let Some(name) = rest.strip_prefix("package") else {
        return String::new();
    };
    let name = name.split([';', '\n', '/']).next().unwrap_or_default();
    name.chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '`')
        .collect()
}

/// Kotlin comments nest.
fn block_comment_length(source: &str) -> usize {
    let mut depth = 0;
    let mut at = 0;
    loop {
        let rest = &source[at..];
        let Some(next) = rest.find("*/").into_iter().chain(rest.find("/*")).min() else {
            return source.len();
        };
        depth += if rest[next..].starts_with("/*") {
            1
        } else {
            -1
        };
        at += next + 2;
        if depth == 0 {
            return at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::declared_package;

    #[test]
    fn package_headers_are_found() {
        for (source, expected) in [
            ("package com.shop;\nclass A {}", "com.shop"),
            ("package com.shop // here\n", "com.shop"),
            ("package `in`.co.shop\n", "in.co.shop"),
            (
                "/*\npackage level docs /* nested */\n*/\n@file:JvmName(\"X\")\npackage a.b\n",
                "a.b",
            ),
            ("import a.B;\n// package no\nclass A {}", ""),
            ("/* open", ""),
        ] {
            assert_eq!(declared_package(source), expected, "{source}");
        }
    }
}

//! Names that Java and Kotlin files of one project offer each other.

mod sites;
use archmonitor_plugin_api::{
    EdgeFact, ImplementationFact, LanguageFacts, LanguageId, PackageId, Site, SourceFile,
    SourceLinks, SupertypeFact, TypeFact, UnresolvedDependency,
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

    /// The edge for an import that names a package of the other language, or a
    /// class in it.
    ///
    /// An import of anything else below the package is none: no file declares
    /// `com.shop.databinding`, so `com.shop.databinding.Views` is generated code
    /// or a library, and not a part of `com.shop`.
    ///
    /// Both languages may share one package. Such an import stays inside it, so
    /// it is dropped: `Some(None)` means resolved without an edge.
    pub fn resolve(&self, item: &UnresolvedDependency) -> Option<Option<EdgeFact>> {
        let (package, member) = self.split(item.target.trim_end_matches(".*"))?;
        if !member.is_empty() && !is_class(member) {
            return None;
        }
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
    /// full. For a one-segment package require a matching source file too:
    /// a member such as `store.Current` is more likely a value.
    pub fn named_in_code(&self, name: &str) -> Option<(PackageId, Option<PathBuf>)> {
        let (package, member) = self.split(name)?;
        let file = self.file_named(package, member);
        (is_class(member) && (package.contains('.') || file.is_some()))
            .then(|| (PackageId::new(&self.language, package), file))
    }

    /// Record a supertype. `own` is what this language found for it: a type, or
    /// the copies of one that several source trees declare. The other language
    /// decides when it may declare a name that comes before that.
    pub fn record_supertype<'a>(
        &self,
        mut supertype: SupertypeFact,
        own: impl IntoIterator<Item = &'a TypeFact>,
        target: Option<Site>,
        wildcards: Vec<String>,
        origin: Option<(&dyn SourceLinks, &Site)>,
        facts: &mut LanguageFacts,
    ) {
        let own: Vec<&TypeFact> = own.into_iter().collect();
        // Copies share their name.
        let own_name = own.first().map(|own| &own.qualified_name);
        if let Some(own_name) = own_name {
            let names = &mut supertype.names;
            let known = names.iter().position(|name| name == own_name);
            names.truncate(known.unwrap_or(0));
        }
        let peer_star = !wildcards.is_empty()
            && target.is_some()
            && own_name.is_some_and(|name| wildcards.contains(name))
            && wildcards.iter().any(|name| self.may_declare(name));
        if peer_star || supertype.names.iter().any(|name| self.may_declare(name)) {
            supertype.names.extend(own_name.cloned());
            let targets = match (target, origin) {
                (Some(target), _) => vec![target],
                (None, Some((links, site)))
                    if facts.sites.declarations.get(site) == Some(&supertype.implementor) =>
                {
                    links.implementation_targets(site)
                }
                _ => Vec::new(),
            };
            let at = facts.supertypes.len();
            if !targets.is_empty() && wildcards.len() > 1 {
                facts.sites.wildcard_parents.insert(at, wildcards);
            }
            if !targets.is_empty() {
                facts.sites.parents.insert(at, targets);
            }
            facts.supertypes.push(supertype);
            return;
        }
        let implemented = own.iter().map(|own| ImplementationFact {
            implementor: supertype.implementor.clone(),
            contract: own.id.clone(),
            file: supertype.file.clone(),
            line: supertype.line,
        });
        facts.implementations.extend(implemented);
    }

    /// Whether the other language may declare a type with this full name.
    pub fn may_declare(&self, name: &str) -> bool {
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

/// Whether what follows a package starts with a class, going by its capital letter.
fn is_class(member: &str) -> bool {
    member.starts_with(char::is_uppercase)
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
    use super::{declared_package, JvmPeers};
    use archmonitor_plugin_api::{LanguageId, PackageId, SourceFile, UnresolvedDependency};

    /// The package that an import of `target` in `com.shop.ui` leads to, when
    /// the other language declares `com.shop`.
    fn imported_package(target: &str) -> Option<String> {
        let kotlin = LanguageId::kotlin();
        let file = SourceFile {
            path: "/project/Shop.kt".into(),
            relative_path: "Shop.kt".into(),
            language: kotlin.clone(),
            contents: "package com.shop\n".to_string(),
        };
        let import = UnresolvedDependency {
            from_package: Some(PackageId::new(&LanguageId::java(), "com.shop.ui")),
            from_file: "Ui.java".into(),
            line: 1,
            target: target.to_string(),
            external: false,
            in_test: false,
        };
        let edge = JvmPeers::new(&[file], kotlin).resolve(&import)??;
        Some(edge.to_package.as_str().to_string())
    }

    #[test]
    fn only_a_package_or_a_class_in_it_is_imported_from_the_other_language() {
        for target in [
            "com.shop.*",
            "com.shop.Shop",
            "com.shop.Shop.Row",
            "com.shop.ShopKt.open",
            "com.shop.Shop.*",
        ] {
            let found = imported_package(target);
            assert_eq!(found.as_deref(), Some("kotlin:com.shop"), "{target}");
        }
        for target in [
            "com.shop.databinding.Views",
            "com.shop.sdk.v2.*",
            "com.shop.sdk.*",
            "com.other.Lib",
        ] {
            assert_eq!(imported_package(target), None, "{target}");
        }
    }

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

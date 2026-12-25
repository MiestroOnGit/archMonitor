//! Find the package or file that a name in a question stands for.

use super::new_package::{directory_of, package_at};
use super::UnitName;
use crate::facade::spelling::Spelling;
use crate::facade::FacadeError;
use crate::graph::{ArchGraph, GraphPackage};
use archmonitor_plugin_api::{slash_path, LanguageFrontend, LanguageId};
use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// How many packages an error message names.
const SHOWN_NAMES: usize = 5;

/// One end of a dependency.
pub(super) struct Unit {
    pub(super) package: GraphPackage,
    /// The file, if the question names one.
    pub(super) file: Option<PathBuf>,
}

impl Unit {
    pub(super) fn name(&self) -> String {
        match &self.file {
            Some(file) => slash_path(file),
            None => self.package.name.clone(),
        }
    }
}

pub(super) struct Lookup<'a> {
    graph: &'a ArchGraph,
    frontends: &'a [Box<dyn LanguageFrontend>],
    spelling: Spelling,
}

impl<'a> Lookup<'a> {
    pub(super) fn new(
        graph: &'a ArchGraph,
        frontends: &'a [Box<dyn LanguageFrontend>],
        spelling: Spelling,
    ) -> Self {
        Self {
            graph,
            frontends,
            spelling,
        }
    }

    /// The name with its paths as the graph has them.
    fn spelled(&self, name: &UnitName) -> UnitName {
        let in_graph = |path: &String| self.spelling.in_graph(&cleaned(path));
        UnitName {
            name: match name.is_path {
                true => in_graph(&name.name),
                false => cleaned(&name.name),
            },
            path: name.path.as_ref().map(in_graph),
            exists: name.exists,
            is_path: name.is_path,
        }
    }

    pub(super) fn unit(&self, name: &UnitName) -> Result<Unit, FacadeError> {
        let name = &self.spelled(name);
        match self.known(name, None)? {
            Some(unit) => Ok(unit),
            None => self.new_unit(name, None),
        }
    }

    fn known(
        &self,
        name: &UnitName,
        language: Option<&LanguageId>,
    ) -> Result<Option<Unit>, FacadeError> {
        if name.is_path {
            return self.at_path(&name.name, language);
        }
        let by_name = || self.existing(&name.name, language);
        let by_path = || match &name.path {
            Some(path) => self.at_path(path, language),
            None => Ok(None),
        };
        // The directory of a module can have the name of a package deep inside it.
        let found = if name.exists { by_path()? } else { by_name()? };
        match found {
            Some(unit) => Ok(Some(unit)),
            None if name.exists => by_name(),
            None => by_path(),
        }
    }

    /// Both ends of a dependency. A directory can hold packages of two languages, and
    /// a new package has none yet, so each end helps to find the other.
    pub(super) fn pair(&self, from: &UnitName, to: &UnitName) -> Result<(Unit, Unit), FacadeError> {
        let (from, to) = (&self.spelled(from), &self.spelled(to));
        let language = |unit: &Option<Unit>| Some(unit.as_ref()?.package.language.clone());
        let hint = language(&self.known(to, None)?);
        let known_from = self.known(from, hint.as_ref())?;
        let from = match known_from {
            Some(unit) => unit,
            None => self.new_unit(from, hint.as_ref())?,
        };
        let hint = Some(&from.package.language);
        let to = match self.known(to, hint)? {
            Some(unit) => unit,
            None => self.new_unit(to, hint)?,
        };
        Ok((from, to))
    }

    fn existing(
        &self,
        name: &str,
        language: Option<&LanguageId>,
    ) -> Result<Option<Unit>, FacadeError> {
        if let Some(unit) = self.file(name) {
            return Ok(Some(unit));
        }
        self.package(
            name,
            language,
            &[
                &|package| package.name == name || package.id.as_str() == name,
                &|package| slash_path(&package.path) == name,
                &|package| ends_with_name(&package.name, name),
            ],
        )
    }

    fn at_path(
        &self,
        path: &str,
        language: Option<&LanguageId>,
    ) -> Result<Option<Unit>, FacadeError> {
        match self.file(path) {
            Some(unit) => Ok(Some(unit)),
            None => self.package(
                path,
                language,
                &[&|package| slash_path(&package.path) == path],
            ),
        }
    }

    fn file(&self, path: &str) -> Option<Unit> {
        let file = Path::new(path);
        let mut packages = self.graph.packages.values();
        let package = packages.find(|package| package.files.iter().any(|it| it == file))?;
        Some(Unit {
            package: package.clone(),
            file: Some(file.to_path_buf()),
        })
    }

    /// The package that the first of `matches` finds.
    fn package(
        &self,
        name: &str,
        language: Option<&LanguageId>,
        matches: &[&dyn Fn(&GraphPackage) -> bool],
    ) -> Result<Option<Unit>, FacadeError> {
        for is_match in matches {
            let packages = self.graph.packages.values();
            let found: Vec<_> = packages.filter(|package| is_match(package)).collect();
            let names: BTreeSet<&str> = found.iter().map(|package| &*package.name).collect();
            if names.len() > 1 {
                return Err(FacadeError::Message(format!(
                    "'{name}' can be {}; name one of them",
                    listed(&names)
                )));
            }
            let is_other_language = |package: &&GraphPackage| Some(&package.language) != language;
            let best = |package: &&GraphPackage| {
                (is_other_language(package), Reverse(package.files.len()))
            };
            if let Some(package) = found.into_iter().min_by_key(best) {
                let package = package.clone();
                return Ok(Some(Unit {
                    package,
                    file: None,
                }));
            }
        }
        Ok(None)
    }

    /// A package or file that does not exist yet. Only a path says where it will be.
    fn new_unit(
        &self,
        name: &UnitName,
        language: Option<&LanguageId>,
    ) -> Result<Unit, FacadeError> {
        let path = Path::new(name.path.as_ref().unwrap_or(&name.name));
        let is_path = name.is_path || name.exists || name.name.contains('/');
        let name = &name.name;
        let language_of_file = self.language_of(path);
        let is_file = language_of_file.as_ref().is_some_and(|language| {
            !self.is_like_a_package(name) || self.has_files_in(directory_of(path), language)
        });
        if !is_path && !is_file {
            return Err(self.unknown(name));
        }
        let (directory, file, language) = match language_of_file {
            Some(language) => {
                let directory = directory_of(path);
                (directory, Some(path.to_path_buf()), language)
            }
            None => {
                let language = language.cloned().or_else(|| self.main_language());
                let language = language.ok_or_else(|| self.unknown(name))?;
                (path, None, language)
            }
        };
        // Where a Rust module is depends on its file, and other packages are directories.
        let place = file.as_deref().filter(|_| language.as_str() == "rust");
        let place = place.unwrap_or(directory);
        let package = package_at(self.graph, place, language).ok_or_else(|| {
            FacadeError::Message(format!(
                "nothing tells what a new package in {} will be called; ask about one that exists",
                slash_path(place)
            ))
        })?;
        Ok(Unit { package, file })
    }

    /// Whether `com.x.js` starts as a package does, and so is no file.
    fn is_like_a_package(&self, name: &str) -> bool {
        let Some((start, rest)) = name.split_once('.') else {
            return false;
        };
        let mut packages = self.graph.packages.values();
        let is_like = |name: &str| name.split_once('.').is_some_and(|(it, _)| it == start);
        rest.contains('.') && packages.any(|package| is_like(&package.name))
    }

    fn has_files_in(&self, directory: &Path, language: &LanguageId) -> bool {
        let mut files = self.graph.files.iter();
        files.any(|file| file.language == *language && directory_of(&file.path) == directory)
    }

    fn language_of(&self, file: &Path) -> Option<LanguageId> {
        let extension = file.extension()?.to_str()?;
        let mut frontends = self.frontends.iter();
        let frontend = frontends.find(|item| item.file_extensions().contains(&extension));
        frontend.map(|frontend| frontend.id())
    }

    /// The language with the most files in the project.
    fn main_language(&self) -> Option<LanguageId> {
        let languages: BTreeSet<&LanguageId> =
            self.graph.files.iter().map(|file| &file.language).collect();
        let files = |language: &&LanguageId| {
            let files = self.graph.files.iter();
            files.filter(|file| file.language == **language).count()
        };
        languages.into_iter().max_by_key(files).cloned()
    }

    fn unknown(&self, name: &str) -> FacadeError {
        let wanted = name.to_lowercase();
        let packages = self.graph.packages.values();
        let similar: BTreeSet<&str> = packages
            .map(|package| package.name.as_str())
            .filter(|package| package.to_lowercase().contains(&wanted))
            .collect();
        let hint = if similar.is_empty() {
            String::new()
        } else {
            format!("similar names are {}; ", listed(&similar))
        };
        FacadeError::Message(format!(
            "no package or file is called '{name}'; {hint}name a new one by its path, such as src/{name}"
        ))
    }
}

/// `./src/api/` is `src/api`.
fn cleaned(name: &str) -> String {
    let name = name.replace('\\', "/");
    let name = name.strip_prefix("./").unwrap_or(&name);
    name.trim_end_matches('/').to_string()
}

/// Whether `name` is the last part of a package name, as `domain` of `src/domain`.
fn ends_with_name(package: &str, name: &str) -> bool {
    let before = package.strip_suffix(name);
    before.is_some_and(|before| before.ends_with(['/', '.', ':']))
}

fn listed(names: &BTreeSet<&str>) -> String {
    let shown: Vec<&str> = names.iter().take(SHOWN_NAMES).copied().collect();
    let more = names.len() - shown.len();
    let shown = shown.join(", ");
    if more == 0 {
        shown
    } else {
        format!("{shown}, and {more} more")
    }
}

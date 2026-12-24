//! Find the package or file that a name in a question stands for.

use crate::facade::FacadeError;
use crate::graph::{ArchGraph, GraphPackage};
use crate::rules::is_test_path;
use crate::scope::Scoped;
use archmonitor_plugin_api::{slash_path, LanguageFrontend, LanguageId, PackageId};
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

    /// The file that gets the import. For a package, that is one with production
    /// code, because many rules skip tests.
    pub(super) fn importing_file(&self) -> PathBuf {
        let files = &self.package.files;
        let is_production = |file: &&PathBuf| !is_test_path(file, &Scoped::default());
        let file = self.file.as_ref();
        let file = file.or_else(|| files.iter().find(is_production));
        file.or(files.first())
            .cloned()
            .unwrap_or_else(|| self.package.path.join("new"))
    }
}

pub(super) struct Lookup<'a> {
    graph: &'a ArchGraph,
    frontends: &'a [Box<dyn LanguageFrontend>],
}

impl<'a> Lookup<'a> {
    pub(super) fn new(graph: &'a ArchGraph, frontends: &'a [Box<dyn LanguageFrontend>]) -> Self {
        Self { graph, frontends }
    }

    pub(super) fn unit(&self, name: &str) -> Result<Unit, FacadeError> {
        let name = cleaned(name);
        match self.existing(&name, None)? {
            Some(unit) => Ok(unit),
            None => self.new_unit(&name, None),
        }
    }

    /// Both ends of a dependency. A directory can hold packages of two languages, and
    /// a new package has none yet, so each end helps to find the other.
    pub(super) fn pair(&self, from: &str, to: &str) -> Result<(Unit, Unit), FacadeError> {
        let (from, to) = (cleaned(from), cleaned(to));
        let language = |unit: &Option<Unit>| Some(unit.as_ref()?.package.language.clone());
        let hint = language(&self.existing(&to, None)?);
        let known_from = self.existing(&from, hint.as_ref())?;
        let from = match known_from {
            Some(unit) => unit,
            None => self.new_unit(&from, hint.as_ref())?,
        };
        let hint = Some(&from.package.language);
        let to = match self.existing(&to, hint)? {
            Some(unit) => unit,
            None => self.new_unit(&to, hint)?,
        };
        Ok((from, to))
    }

    fn existing(
        &self,
        name: &str,
        language: Option<&LanguageId>,
    ) -> Result<Option<Unit>, FacadeError> {
        let packages = || self.graph.packages.values();
        let file = Path::new(name);
        if let Some(package) = packages().find(|package| package.files.iter().any(|it| it == file))
        {
            return Ok(Some(Unit {
                package: package.clone(),
                file: Some(file.to_path_buf()),
            }));
        }
        let matches: [&dyn Fn(&GraphPackage) -> bool; 3] = [
            &|package| package.name == name || package.id.as_str() == name,
            &|package| slash_path(&package.path) == name,
            &|package| ends_with_name(&package.name, name),
        ];
        for is_match in matches {
            let found: Vec<_> = packages().filter(|package| is_match(package)).collect();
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
    fn new_unit(&self, name: &str, language: Option<&LanguageId>) -> Result<Unit, FacadeError> {
        if !name.contains('/') {
            return Err(self.unknown(name));
        }
        let path = Path::new(name);
        let (directory, file, language) = match self.language_of(path) {
            Some(language) => {
                let directory = path.parent().unwrap_or(path);
                (directory, Some(path.to_path_buf()), language)
            }
            None => {
                let language = language.cloned().or_else(|| self.main_language());
                let language = language.ok_or_else(|| self.unknown(name))?;
                (path, None, language)
            }
        };
        let mut packages = self.graph.packages.values();
        let known =
            packages.find(|package| package.path == directory && package.language == language);
        let package = known.cloned().unwrap_or_else(|| {
            let name = slash_path(directory);
            GraphPackage {
                id: PackageId::new(&language, &name),
                name,
                language,
                path: directory.to_path_buf(),
                parent: None,
                children: Vec::new(),
                files: Vec::new(),
            }
        });
        Ok(Unit { package, file })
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

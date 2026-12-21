//! Turn pending declarations into facts once every file is known.

use crate::collect::{Pending, PendingFile};
use crate::modules::{ImportTarget, Modules};
use crate::packages::package_id;
use archmonitor_plugin_api::{EdgeFact, ExtractContext, LanguageFacts, UnresolvedDependency};
use std::collections::HashMap;

pub(crate) fn resolve(cx: &ExtractContext, pending: Pending, facts: &mut LanguageFacts) {
    let modules = Modules::load(&cx.project_root, &cx.files);
    let Pending {
        packages,
        clauses,
        files,
    } = pending;
    let resolver = ImportResolver {
        modules: &modules,
        clauses: &clauses,
    };
    for file in &files {
        resolver.add_imports(file, facts);
    }
    facts.packages = packages.into_facts();
}

struct ImportResolver<'a> {
    modules: &'a Modules,
    /// Packages that hold Go files, with the name in their package clause.
    clauses: &'a HashMap<String, String>,
}

impl ImportResolver<'_> {
    fn add_imports(&self, file: &PendingFile, facts: &mut LanguageFacts) {
        for import in &file.imports {
            let target = self.modules.resolve(&import.path);
            match target {
                ImportTarget::Directory(dir) if self.clauses.contains_key(&dir) => {
                    facts.edges.push(EdgeFact {
                        from_package: package_id(&file.package),
                        from_file: file.path.clone(),
                        to_package: package_id(&dir),
                        to_file: None,
                        line: import.line,
                        raw_target: import.path.clone(),
                    });
                }
                // `import "C"` turns on cgo.
                _ if import.path == "C" => {}
                other => facts.unresolved.push(UnresolvedDependency {
                    from_package: Some(package_id(&file.package)),
                    from_file: file.path.clone(),
                    line: import.line,
                    target: import.path.clone(),
                    external: matches!(other, ImportTarget::External),
                }),
            }
        }
    }
}

use super::ArchGraph;
use archmonitor_plugin_api::slash_path;
use std::collections::BTreeMap;

/// How many functions the code has by file, scope and name. Those without a scope are left
/// out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FunctionNames(BTreeMap<(String, String, String), usize>);

impl FunctionNames {
    pub(crate) const NONE: Self = Self(BTreeMap::new());

    pub(crate) fn of(graph: &ArchGraph) -> Self {
        let mut names = Self::default();
        for function in &graph.functions {
            if let Some(scope) = &function.scope {
                let file = slash_path(&function.file);
                let key = (file, scope.clone(), function.name.clone());
                *names.0.entry(key).or_default() += 1;
            }
        }
        names
    }

    pub(crate) fn count(&self, file: &str, scope: &str, name: &str) -> usize {
        let key = (file.to_string(), scope.to_string(), name.to_string());
        self.0.get(&key).copied().unwrap_or(0)
    }
}

use crate::config::Severity;
use crate::graph::{ArchGraph, GraphPackage, GraphType, ResolvedEdge};
use crate::policy::{PolicyIndex, ResolvedPolicy, ResolvedRule, RuleParams};
use crate::report::{Finding, RelatedLocation};
use crate::scope::{relative_to, PackageNames, Scoped};
use archmonitor_plugin_api::{slash_path, LanguageId, PackageId, TypeId};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

pub(crate) fn package_rule(
    policies: &PolicyIndex,
    package: &GraphPackage,
    rule_id: &str,
) -> Option<ResolvedRule> {
    let policy = policies.for_package(package);
    active_rule(&policy, rule_id, &package.path)
}

/// The rule for a dependency: that of the package with the import, unless it
/// excludes the importing file.
pub(crate) fn import_rule(
    policies: &PolicyIndex,
    from: &GraphPackage,
    from_file: &Path,
    rule_id: &str,
) -> Option<ResolvedRule> {
    package_rule(policies, from, rule_id)
        .filter(|rule| !path_excluded(from_file, &rule.params.exclude))
}

/// The rule for a package that several languages may share: the first of them
/// that has it enabled.
pub(crate) fn shared_package_rule<'a>(
    graph: &'a ArchGraph,
    policies: &PolicyIndex,
    id: &PackageId,
    rule_id: &str,
) -> Option<(&'a GraphPackage, ResolvedRule)> {
    let packages = graph.shared_packages(id).into_iter();
    packages
        .filter_map(|package| Some((package, package_rule(policies, package, rule_id)?)))
        .next()
}

pub(crate) fn type_rule(
    policies: &PolicyIndex,
    ty: &GraphType,
    rule_id: &str,
) -> Option<ResolvedRule> {
    let policy = policies.for_type(ty);
    active_rule(&policy, rule_id, &ty.file)
}

pub(crate) fn language_path_rule(
    policies: &PolicyIndex,
    language: &LanguageId,
    path: &Path,
    rule_id: &str,
) -> Option<ResolvedRule> {
    let policy = policies.for_language_path(language, path);
    active_rule(&policy, rule_id, path)
}

pub(crate) fn package_policy(
    policies: &PolicyIndex,
    package: &GraphPackage,
) -> Arc<ResolvedPolicy> {
    policies.for_package(package)
}

fn active_rule(policy: &ResolvedPolicy, rule_id: &str, subject: &Path) -> Option<ResolvedRule> {
    let rule = policy.rule(rule_id)?;
    if !rule.enabled || rule.severity == Severity::Off {
        return None;
    }
    if path_excluded(subject, &rule.params.exclude) {
        return None;
    }
    Some(rule.clone())
}

pub(crate) fn path_excluded(path: &Path, patterns: &Scoped<Vec<String>>) -> bool {
    if patterns.value.is_empty() {
        return false;
    }
    let Some(globs) = cached_globs(&patterns.value) else {
        return false;
    };
    glob_matches_path(&globs, &slash_path(&relative_to(&patterns.directory, path)))
}

pub(crate) fn glob_matches_any(patterns: &[String], candidates: &[&str]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let Some(globs) = cached_globs(patterns) else {
        return false;
    };
    candidates.iter().any(|candidate| {
        let slash = candidate.replace('\\', "/");
        glob_matches_path(&globs, &slash) || globs.is_match(&slash)
    })
}

pub(crate) fn subject_matches_glob(pattern: &str, package: &PackageNames<'_>) -> bool {
    let name = as_path(&package.name);
    // `com.example.domain` and `app::domain` cover what is below them, as
    // `src/domain` does.
    let patterns = [pattern.to_string(), as_path(pattern)];
    glob_matches_any(
        &patterns,
        &[&package.name, &name, &package.path, &package.id],
    )
}

thread_local! {
    static GLOBS: RefCell<HashMap<Vec<String>, Option<Rc<GlobSet>>>> = RefCell::default();
}

/// Rules ask for the same few patterns once per package or edge, and compiling a
/// glob costs far more than matching it.
fn cached_globs(patterns: &[String]) -> Option<Rc<GlobSet>> {
    GLOBS.with_borrow_mut(|globs| {
        if let Some(found) = globs.get(patterns) {
            return found.clone();
        }
        let compiled = compile_globs(patterns).ok().map(Rc::new);
        globs.insert(patterns.to_vec(), compiled.clone());
        compiled
    })
}

/// A dotted or `::` name with slashes. Paths stay as they are.
fn as_path(name: &str) -> String {
    if name.contains('/') {
        name.to_string()
    } else {
        name.replace("::", "/").replace('.', "/")
    }
}

fn compile_globs(patterns: &[String]) -> Result<GlobSet, globset::Error> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let normalized = pattern.replace('\\', "/");
        builder.add(Glob::new(&normalized)?);
        if !normalized.contains('/') && !normalized.contains('\\') {
            builder.add(Glob::new(&format!("**/{normalized}"))?);
        }
        if !normalized.contains('*') && !normalized.contains('?') && !normalized.contains('[') {
            builder.add(Glob::new(&format!("{normalized}/**"))?);
            if !normalized.contains('/') {
                builder.add(Glob::new(&format!("**/{normalized}/**"))?);
            }
        }
    }
    builder.build()
}

fn glob_matches_path(globs: &GlobSet, slash: &str) -> bool {
    if slash.is_empty() {
        return globs.is_match(".") || globs.is_match("");
    }
    if globs.is_match(slash) {
        return true;
    }
    if let Some(name) = Path::new(slash).file_name().and_then(|name| name.to_str()) {
        if globs.is_match(name) {
            return true;
        }
    }
    globs.is_match(format!("{slash}/__archmonitor__"))
}

pub(crate) fn finding(
    rule_id: &str,
    severity: Severity,
    message: String,
    file: Option<std::path::PathBuf>,
    line: Option<u32>,
    package: Option<String>,
    type_name: Option<String>,
) -> Finding {
    Finding {
        builds: Vec::new(),
        rule_id: rule_id.to_string(),
        severity,
        message,
        file,
        line,
        package,
        type_name,
        scope: None,
        value: None,
        limit: None,
        change: None,
        remediation: None,
        related: Vec::new(),
        dependencies: Vec::new(),
        accepts_path: false,
        copied_code: Default::default(),
        joined_code: Default::default(),
    }
}

pub(crate) fn package_finding(
    rule: &ResolvedRule,
    package: &GraphPackage,
    message: String,
) -> Finding {
    let file = package
        .files
        .first()
        .cloned()
        .or_else(|| Some(package.path.clone()));
    finding(
        &rule.id,
        rule.severity,
        message,
        file,
        None,
        Some(package.name.clone()),
        None,
    )
}

pub(crate) fn edge_is_resolved(graph: &ArchGraph, to_package: &PackageId) -> bool {
    graph.packages.contains_key(to_package)
}

pub(crate) fn package_depth(graph: &ArchGraph, package: &GraphPackage) -> u64 {
    let mut depth = 0;
    let mut current = package.parent.clone();
    let mut seen = HashSet::new();
    seen.insert(package.id.clone());
    while let Some(parent_id) = current {
        if !seen.insert(parent_id.clone()) {
            break;
        }
        let Some(parent) = graph.packages.get(&parent_id) else {
            break;
        };
        depth += 1;
        current = parent.parent.clone();
    }
    depth
}

pub(crate) fn file_lives_directly_in_package(package: &GraphPackage, file: &Path) -> bool {
    let package_path = slash_path(&package.path);
    let file_slash = slash_path(file);
    match file.parent() {
        Some(parent) => {
            let parent_slash = slash_path(parent);
            parent_slash == package_path
                || (parent_slash.is_empty()
                    && (package_path.is_empty()
                        || package_path == "."
                        || !file_slash.contains('/')))
        }
        None => true,
    }
}

pub(crate) fn skip_contract_language(language: &LanguageId) -> bool {
    matches!(language.as_str(), "javascript" | "c")
}

pub(crate) fn skip_function_language(language: &LanguageId) -> bool {
    language.as_str() == "stub"
}

/// Direct implementors of each contract.
pub(crate) struct Implementors<'a>(HashMap<&'a TypeId, Vec<&'a TypeId>>);

impl<'a> Implementors<'a> {
    pub(crate) fn new(graph: &'a ArchGraph) -> Self {
        let mut found: HashMap<&TypeId, Vec<&TypeId>> = HashMap::new();
        for fact in &graph.implementations {
            let implementors = found.entry(&fact.contract).or_default();
            implementors.push(&fact.implementor);
        }
        Self(found)
    }

    /// Concrete types below a contract, through any number of other contracts. An
    /// implementor that the project does not declare, such as `u8`, is concrete.
    pub(crate) fn concrete_count(&self, graph: &ArchGraph, contract: &TypeId) -> u64 {
        let mut seen = HashSet::from([contract]);
        let mut queue = VecDeque::from([contract]);
        let mut concrete = 0;
        while let Some(current) = queue.pop_front() {
            let children = self.0.get(current).into_iter().flatten();
            let new: Vec<&TypeId> = children.copied().filter(|id| seen.insert(id)).collect();
            let is_concrete = |id: &&&TypeId| graph.types.get(*id).is_none_or(|ty| ty.is_concrete);
            concrete += new.iter().filter(is_concrete).count() as u64;
            queue.extend(new);
        }
        concrete
    }
}

pub(crate) fn resolved_max(params: &RuleParams, default: u64) -> u64 {
    params.max.unwrap_or(default)
}

pub(crate) fn resolved_min(params: &RuleParams, default: u64) -> u64 {
    params.min.unwrap_or(default)
}

pub(crate) fn internal_names_for(language: &LanguageId, policy: &ResolvedPolicy) -> Vec<String> {
    crate::encapsulation::internal_names_in(language, &policy.encapsulation.internal_names)
}

pub(crate) fn public_entries_for(language: &LanguageId, policy: &ResolvedPolicy) -> Vec<String> {
    if let Some(entries) = policy.encapsulation.public_entries.get(language.as_str()) {
        return entries.clone();
    }
    crate::encapsulation::default_public_entries(language)
}

pub(crate) fn path_has_internal_name(path: &Path, internal_names: &[String]) -> bool {
    path.components().any(|component| {
        component
            .as_os_str()
            .to_str()
            .map(|segment| {
                name_matches_internal(segment, internal_names)
                    || Path::new(segment)
                        .file_stem()
                        .and_then(|stem| stem.to_str())
                        .map(|stem| name_matches_internal(stem, internal_names))
                        .unwrap_or(false)
            })
            .unwrap_or(false)
    })
}

pub(crate) fn name_matches_internal(name: &str, internal_names: &[String]) -> bool {
    if internal_names.iter().any(|internal| internal == name) {
        return true;
    }
    name.split(['.', '/', ':'])
        .filter(|segment| !segment.is_empty())
        .any(|segment| {
            internal_names.iter().any(|internal| internal == segment)
                || Path::new(segment)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(|stem| internal_names.iter().any(|internal| internal == stem))
                    .unwrap_or(false)
        })
}

pub(crate) fn file_name_is_entry(path: &Path, entries: &[String]) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(|name| entries.iter().any(|entry| entry == name))
        .unwrap_or(false)
}

pub(crate) fn is_header_file(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref(),
        Some("h" | "hh" | "hpp" | "hxx")
    )
}

pub(crate) fn header_in_include_or_root(package: &GraphPackage, file: &Path) -> bool {
    if !is_header_file(file) {
        return false;
    }
    if file_lives_directly_in_package(package, file) {
        return true;
    }
    slash_path(file)
        .split('/')
        .any(|segment| segment == "include")
}

/// An import as a step of a longer path.
pub(crate) fn related_edge(graph: &ArchGraph, edge: &ResolvedEdge) -> RelatedLocation {
    RelatedLocation {
        file: edge.from_file.clone(),
        line: Some(edge.line),
        message: format!(
            "{} depends on {} ({})",
            package_name(graph, &edge.from_package),
            package_name(graph, &edge.to_package),
            edge.raw_target
        ),
    }
}

pub(crate) fn package_name<'a>(graph: &'a ArchGraph, id: &'a PackageId) -> &'a str {
    graph
        .packages
        .get(id)
        .map_or(id.as_str(), |package| package.name.as_str())
}

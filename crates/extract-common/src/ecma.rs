//! What the TypeScript and JavaScript frontends share.

mod aliases;
mod functions;
mod modules;
mod paths;
mod references;
mod tsconfig;
mod type_comments;
mod usage;
mod workspace;

pub use aliases::{Aliases, ConfigReader};
pub use functions::FUNCTION_SYNTAX;
pub use modules::{resolve_imports, PendingImport};
pub use paths::{
    is_relative_specifier, looks_like_framework_alias, normalize_rel, package_name, parent_dir,
    unquote,
};
pub use type_comments::comment_imports;
pub use usage::{AliasRoutes, EcmaUsage};

pub fn is_require(literal: crate::Node<'_>, source: &str) -> bool {
    let Some(parent) = literal.parent() else {
        return false;
    };
    parent.kind() == "import_require_clause"
        || parent
            .parent()
            .and_then(|n| n.child_by_field_name("function"))
            .is_some_and(|n| crate::node_text(n, source) == "require")
}

/// The literal argument of `import()` or `require()`, including its delimiters.
/// A webpack comment can precede it. Interpolation needs runtime values.
pub fn import_literal<'a>(call: crate::Node<'a>, source: &str) -> Option<crate::Node<'a>> {
    let function = call.child_by_field_name("function")?;
    let require =
        function.kind() == "identifier" && crate::node_text(function, source) == "require";
    if !require && function.kind() != "import" {
        return None;
    }
    let args = call.child_by_field_name("arguments")?;
    let first = args
        .named_children(&mut args.walk())
        .find(|n| n.kind() != "comment")?;
    let fixed = first.kind() == "template_string"
        && !first.has_error()
        && !first
            .named_children(&mut first.walk())
            .any(|n| n.kind() == "template_substitution");
    (first.kind() == "string" || fixed).then_some(first)
}

//! What a name in the code stands for: a variable, a field, or a type.

use super::Bodies;
use crate::syntax::qualified_name;
use crate::usage::class_table::{Ty, Unseen};
use extract_common::node_text;
use std::collections::HashMap;
use tree_sitter::Node;

/// The variables in reach, innermost last.
#[derive(Default)]
pub(super) struct Scopes {
    open: Vec<Scope>,
}

#[derive(Default)]
struct Scope {
    variables: HashMap<String, Ty>,
    type_parameters: Vec<String>,
}

impl Scopes {
    pub(super) fn open(&mut self, type_parameters: Vec<String>) {
        self.open.push(Scope {
            type_parameters,
            ..Scope::default()
        });
    }

    pub(super) fn close(&mut self) {
        self.open.pop();
    }

    pub(super) fn bind(&mut self, name: String, ty: Ty) {
        if let Some(scope) = self.open.last_mut() {
            scope.variables.insert(name, ty);
        }
    }

    fn variable(&self, name: &str) -> Option<&Ty> {
        let mut scopes = self.open.iter().rev();
        scopes.find_map(|scope| scope.variables.get(name))
    }

    fn has_type_parameter(&self, name: &str) -> bool {
        let mut parameters = self.open.iter().flat_map(|scope| &scope.type_parameters);
        parameters.any(|parameter| parameter == name)
    }
}

impl Bodies<'_> {
    /// The type that `written` names here.
    pub(super) fn resolve(&self, written: &str) -> Ty {
        if self
            .scopes
            .has_type_parameter(written.trim_end_matches("[]"))
        {
            return Ty::Unknown;
        }
        self.project.resolve(written, self.unit, self.class)
    }

    pub(super) fn type_in(&self, node: Node<'_>, field: &str) -> Ty {
        let ty = node.child_by_field_name(field);
        let written = ty.map(|ty| super::written_type(ty, self.source));
        written.map_or(Ty::Unknown, |written| self.resolve(&written))
    }

    /// The type around the code, the one around that, and so on.
    pub(super) fn classes_around(&self) -> impl Iterator<Item = usize> + '_ {
        let classes = &self.project.table.classes;
        std::iter::successors(self.class, |class| classes[*class].outer)
    }

    pub(super) fn type_of_super(&self) -> Ty {
        let Some(class) = self.class else {
            return Ty::Unknown;
        };
        let supers = &self.project.table.classes[class].supers;
        let own = supers.iter().find(|ty| matches!(ty, Ty::Project(_)));
        let unknown = supers.iter().find(|ty| **ty == Ty::Unknown);
        unknown.or(own).cloned().unwrap_or(Ty::Outside)
    }

    pub(super) fn type_of_name(&self, node: Node<'_>) -> Ty {
        let name = node_text(node, self.source);
        if let Some(ty) = self.scopes.variable(name) {
            return ty.clone();
        }
        let table = &self.project.table;
        for class in self.classes_around() {
            if let Some(ty) = table.field(class, name) {
                return ty.clone();
            }
        }
        if let Some(ty) = self.static_field(name) {
            return ty;
        }
        match self.resolve(name) {
            Ty::Project(class) => Ty::Project(class),
            // `log` or `MAX` may be a field that a supertype or a tool adds.
            Ty::Unknown => Ty::Unknown,
            _ if is_constant(name) || !name.starts_with(char::is_uppercase) => Ty::Unknown,
            _ => Ty::Outside,
        }
    }

    /// The type of a field that a static import brings in.
    fn static_field(&self, name: &str) -> Option<Ty> {
        let mut classes = self.static_imports(name);
        classes.find_map(|class| self.project.table.field(class?, name).cloned())
    }

    /// The types whose member `name` a static import may bring in. `None` for one that is
    /// not in the project.
    pub(super) fn static_imports<'b>(
        &'b self,
        name: &'b str,
    ) -> impl Iterator<Item = Option<usize>> + 'b {
        let imports = self.unit.imports.iter().filter(|it| it.is_static);
        imports.filter_map(move |import| {
            let class = if import.is_wildcard {
                import.name.as_str()
            } else {
                let (class, member) = import.name.rsplit_once('.')?;
                (member == name).then_some(class)?
            };
            Some(self.project.named(class))
        })
    }

    /// `cart.owner`, or `com.shop.Cart`.
    pub(super) fn visit_field(&mut self, node: Node<'_>) -> Ty {
        let object = self.visit_field_of(node, "object");
        let Some(field) = node.child_by_field_name("field") else {
            return Ty::Unknown;
        };
        let name = node_text(field, self.source);
        let table = &self.project.table;
        match object {
            // `Cart.this`
            ty if name == "this" => ty,
            Ty::Project(class) => {
                let ty = table.field(class, name).cloned();
                ty.or_else(|| table.nested(class, name).map(Ty::Project))
                    .unwrap_or_default()
            }
            Ty::Array(_) if name == "length" => Ty::Number,
            Ty::Unknown => self.type_with_package(node),
            _ => Ty::Unknown,
        }
    }

    fn type_with_package(&self, node: Node<'_>) -> Ty {
        let Some(name) = qualified_name(node, self.source) else {
            return Ty::Unknown;
        };
        if let Some(class) = self.project.named(&name) {
            return Ty::Project(class);
        }
        // `java.util.List`
        let last = name.rsplit('.').next().unwrap_or_default();
        let first = name.split('.').next().unwrap_or_default();
        let is_library = last.starts_with(char::is_uppercase)
            && !is_constant(last)
            && self.scopes.variable(first).is_none()
            && crate::syntax::is_jdk_or_external_prefix(&name);
        if is_library {
            Ty::Outside
        } else {
            Ty::Unknown
        }
    }

    /// Whether a type around the code has a supertype that is not in the project.
    pub(super) fn unseen_around(&self) -> Unseen {
        let table = &self.project.table;
        let unseen = self
            .classes_around()
            .map(|class| table.lineage(class).unseen);
        unseen.max().unwrap_or_default()
    }
}

/// `MAX_SIZE`. A single letter is more likely a type.
fn is_constant(name: &str) -> bool {
    name.len() > 1 && !name.contains(char::is_lowercase)
}

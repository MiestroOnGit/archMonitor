//! The types of expressions.

use super::modules::Found;
use super::Project;
use crate::usage::file_facts::{Expression, FileFacts};
use crate::usage::names::Written;
use crate::usage::resolve::targets::Around;
use crate::usage::syntax::OutsideTypes;
use crate::usage::types::Ty;

impl Project {
    /// The type of each expression in a file.
    pub(super) fn expressions(&self, file: &FileFacts) -> Vec<Ty> {
        let mut types: Vec<Ty> = Vec::with_capacity(file.expressions.len());
        for expression in &file.expressions {
            let ty = match expression {
                Expression::Unknown => Ty::Unknown,
                Expression::Outside => Ty::Outside,
                Expression::This(context) => self.own(&file.contexts[*context]),
                Expression::Name { name, context, .. } => {
                    self.named(name, &file.contexts[*context])
                }
                Expression::Member(receiver, name, _) => match &types[*receiver] {
                    Ty::Project(owner) => self.member(owner, name),
                    _ => self.types.named(name),
                },
                Expression::Call(callee) => self.call(file, &types, *callee),
                Expression::Of(written, context) => self.written(written, &file.contexts[*context]),
            };
            types.push(ty);
        }
        types
    }

    fn own(&self, context: &[String]) -> Ty {
        let own = context.last();
        own.map_or(Ty::Unknown, |name| self.types.named(name))
    }

    /// The type of a variable that is a field, or the type with this name.
    fn named(&self, name: &str, context: &[String]) -> Ty {
        let around = context
            .iter()
            .rev()
            .filter(|_| self.traits.has_plain_fields);
        let mut fields = around.filter_map(|owner| self.types.field(owner, name));
        fields.next().unwrap_or_else(|| self.types.named(name))
    }

    fn member(&self, owner: &str, name: &str) -> Ty {
        let field = self.types.field(owner, name);
        // A type in a type.
        field.unwrap_or_else(|| self.types.named(name))
    }

    fn call(&self, file: &FileFacts, types: &[Ty], callee: usize) -> Ty {
        let (functions, prototypes) = match &file.expressions[callee] {
            Expression::Member(receiver, name, module) => match (&types[*receiver], module) {
                (Ty::Project(owner), _) => self.types.methods(owner, name),
                (_, Some(module)) => {
                    if let ty @ Ty::Project(_) = self.types.named(name) {
                        return ty;
                    }
                    match self.in_path(name, &file.paths[*module], &file.imports) {
                        Found::Functions(found) => (found, Vec::new()),
                        Found::Free | Found::Library | Found::Unknown => return Ty::Unknown,
                    }
                }
                _ => return Ty::Unknown,
            },
            Expression::Name { name, context, at } => {
                if let ty @ Ty::Project(_) = self.types.named(name) {
                    return ty;
                }
                let context = &file.contexts[*context];
                match self.around(name, context) {
                    Around::Methods(methods, elsewhere) => (methods, elsewhere),
                    Around::Nothing => {
                        let found = match self.imported(name, *at, &file.imports) {
                            Some(Found::Functions(found)) => found,
                            _ => self.free.get(name).cloned().unwrap_or_default(),
                        };
                        (found, Vec::new())
                    }
                    Around::Field | Around::Unclear => return Ty::Unknown,
                }
            }
            // `cls()` in Python.
            Expression::This(context) => return self.own(&file.contexts[*context]),
            _ => return Ty::Unknown,
        };
        let returned = functions.iter().map(|function| &self.returns[*function]);
        let mut returned = returned.chain(prototypes);
        let first = returned.next().cloned().unwrap_or_default();
        if returned.all(|ty| *ty == first) {
            first
        } else {
            Ty::Unknown
        }
    }

    pub(super) fn written(&self, written: &Written, context: &[String]) -> Ty {
        match written {
            Written::Own => self.own(context),
            Written::Outside => Ty::Outside,
            Written::Unknown => Ty::Unknown,
            Written::Named { name, inner } => {
                let ty = self.types.named(name);
                if ty != Ty::Unknown || self.types.is_unclear(name) {
                    return ty;
                }
                let is_ours = |name: &String| self.types.has(name) || self.types.is_unclear(name);
                let is_outside = match self.traits.outside {
                    OutsideTypes::Any => true,
                    OutsideTypes::These(names) => names.contains(&name.as_str()),
                    OutsideTypes::None => false,
                };
                if !is_outside {
                    Ty::Unknown
                } else if self.traits.has_wrappers && inner.iter().any(is_ours) {
                    Ty::Wrapper
                } else {
                    Ty::Outside
                }
            }
        }
    }
}

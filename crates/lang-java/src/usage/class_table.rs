//! The types of a project with their methods and fields, to find what a call reaches.

use archmonitor_plugin_api::{FunctionDeclaration, UseTarget};
use std::collections::{HashMap, HashSet};

/// What the source says about the type of an expression.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Ty {
    /// A type of the project, by its index.
    Project(usize),
    /// Many values of one type.
    Array(Box<Ty>),
    Text,
    Number,
    Truth,
    /// Any other type that the project does not declare.
    Outside,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Class {
    /// The full name.
    pub(super) name: String,
    pub(super) outer: Option<usize>,
    pub(super) supers: Vec<Ty>,
    /// The declarations of each method, by index.
    pub(super) methods: HashMap<String, Vec<usize>>,
    pub(super) fields: HashMap<String, Ty>,
    /// The types inside it, by their short names.
    pub(super) nested: HashMap<String, usize>,
    /// Methods that it has without a declaration, such as `values` of a Java enum.
    pub(super) given: HashSet<String>,
}

/// The types that a call of a declaration deals with. Its number of arguments is in the
/// declaration.
#[derive(Clone, Debug, Default)]
pub(super) struct Method {
    pub(super) returns: Ty,
    pub(super) parameters: Vec<Ty>,
}

/// What lies behind the supertypes that the project declares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Unseen {
    /// Nothing, apart from what every type has.
    #[default]
    Nothing,
    /// A type of a library.
    Library,
    /// A type that the source does not make out.
    Something,
}

/// A type and all its supertypes in the project, nearest first.
#[derive(Clone, Debug, Default)]
pub(super) struct Lineage {
    pub(super) classes: Vec<usize>,
    pub(super) unseen: Unseen,
}

/// What a call reaches, and the type of its result.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Call {
    pub(super) target: UseTarget,
    pub(super) returns: Ty,
}

impl Call {
    pub(super) fn outside() -> Self {
        Self {
            target: UseTarget::Outside,
            returns: Ty::Unknown,
        }
    }
}

/// Fill `classes` and `methods`, and call `link` once the supertypes are known.
#[derive(Debug, Default)]
pub(super) struct ClassTable {
    pub(super) classes: Vec<Class>,
    /// One for each declaration.
    pub(super) methods: Vec<Method>,
    /// Methods that each type has without a declaration, such as `getClass`.
    pub(super) common: &'static [&'static str],
    lineages: Vec<Lineage>,
}

impl ClassTable {
    /// An empty table. Each type has the methods `common`.
    pub(super) fn new(common: &'static [&'static str]) -> Self {
        Self {
            common,
            ..Self::default()
        }
    }

    /// Follow the supertypes. To be called again when they change.
    pub(super) fn link(&mut self) {
        let classes = 0..self.classes.len();
        self.lineages = classes.map(|class| self.trace(class)).collect();
    }

    fn trace(&self, class: usize) -> Lineage {
        let mut lineage = Lineage::default();
        let mut seen = HashSet::from([class]);
        lineage.classes.push(class);
        let mut next = 0;
        while let Some(class) = lineage.classes.get(next).copied() {
            next += 1;
            let supers = self.classes[class].supers.iter();
            let unseen = supers.clone().map(|ty| match ty {
                Ty::Project(_) => Unseen::Nothing,
                Ty::Unknown => Unseen::Something,
                _ => Unseen::Library,
            });
            lineage.unseen = unseen.fold(lineage.unseen, Unseen::max);
            let known = supers.filter_map(|ty| match ty {
                Ty::Project(class) => Some(*class),
                _ => None,
            });
            lineage.classes.extend(known.filter(|it| seen.insert(*it)));
        }
        lineage
    }

    pub(super) fn lineage(&self, class: usize) -> &Lineage {
        &self.lineages[class]
    }

    pub(super) fn field(&self, class: usize, name: &str) -> Option<&Ty> {
        let classes = self.lineages[class].classes.iter();
        classes
            .flat_map(|class| self.classes[*class].fields.get(name))
            .next()
    }

    /// The type `name` inside a class or one of its supertypes.
    pub(super) fn nested(&self, class: usize, name: &str) -> Option<usize> {
        let classes = self.lineages.get(class).map(|it| it.classes.as_slice());
        let mut classes = classes.unwrap_or(std::slice::from_ref(&class)).iter();
        classes.find_map(|class| self.classes[*class].nested.get(name).copied())
    }

    /// The methods with this name that a value of the class has.
    pub(super) fn methods_named(&self, class: usize, name: &str) -> Vec<usize> {
        let classes = self.lineages[class].classes.iter();
        let methods = classes.filter_map(|class| self.classes[*class].methods.get(name));
        methods.flatten().copied().collect()
    }

    /// What `name(arguments)` on a value of this type reaches. Without arguments, it is a
    /// reference such as `Cart::total`.
    pub(super) fn call(
        &self,
        declarations: &[FunctionDeclaration],
        receiver: &Ty,
        name: &str,
        arguments: Option<&[Ty]>,
    ) -> Call {
        match receiver {
            Ty::Unknown => Call::default(),
            Ty::Project(class) => {
                let named = self.methods_named(*class, name);
                if let Some(call) = self.choose(declarations, &named, arguments) {
                    return call;
                }
                // One with other parameters may only be read wrong.
                if !named.is_empty() {
                    return Call::default();
                }
                self.call_without_declaration(*class, name)
            }
            _ => Call::outside(),
        }
    }

    /// The call of a method that the project does not declare.
    fn call_without_declaration(&self, class: usize, name: &str) -> Call {
        let lineage = &self.lineages[class];
        let mut classes = lineage.classes.iter();
        if classes.any(|class| self.classes[*class].given.contains(name)) {
            // A record has a method for each of its fields.
            let field = self.classes[class].fields.get(name);
            return Call {
                returns: field.cloned().unwrap_or_default(),
                ..Call::outside()
            };
        }
        if self.common.contains(&name) || lineage.unseen == Unseen::Library {
            Call::outside()
        } else {
            Call::default()
        }
    }

    /// The call of one of these declarations. `None` if none of them takes the arguments.
    pub(super) fn choose(
        &self,
        declarations: &[FunctionDeclaration],
        named: &[usize],
        arguments: Option<&[Ty]>,
    ) -> Option<Call> {
        let count = arguments.map(|arguments| arguments.len() as u32);
        let fits = |index: &&usize| declarations[**index].takes(count);
        let mut found: Vec<usize> = named.iter().filter(fits).copied().collect();
        let arguments = arguments.unwrap_or_default();
        let accepts = |index: &usize| {
            let parameters = self.methods[*index].parameters.iter();
            let mut pairs = arguments.iter().zip(parameters);
            !pairs.any(|(argument, parameter)| self.rules_out(argument, parameter))
        };
        if found.iter().any(accepts) {
            found.retain(accepts);
        }
        let mut returns = found.iter().map(|index| &self.methods[*index].returns);
        let first = returns.next()?.clone();
        let returns = if returns.all(|other| *other == first) {
            first
        } else {
            Ty::Unknown
        };
        Some(Call {
            target: UseTarget::Declarations(found.iter().map(|it| *it as u32).collect()),
            returns,
        })
    }

    /// Whether a value of the type `argument` cannot be passed for `parameter`.
    fn rules_out(&self, argument: &Ty, parameter: &Ty) -> bool {
        let is_plain = |ty: &Ty| matches!(ty, Ty::Text | Ty::Number | Ty::Truth);
        match (argument, parameter) {
            (Ty::Project(argument), Ty::Project(parameter)) => {
                let lineage = self.lineage(*argument);
                lineage.unseen != Unseen::Something && !lineage.classes.contains(parameter)
            }
            (Ty::Project(_), other) | (other, Ty::Project(_)) => is_plain(other),
            _ => is_plain(argument) && is_plain(parameter) && argument != parameter,
        }
    }

    /// Tell each declaration which others it overrides, and whether code outside the
    /// project may call it through a supertype.
    pub(super) fn link_overrides(&self, declarations: &mut [FunctionDeclaration]) {
        for (class, lineage) in self.lineages.iter().enumerate() {
            let methods = self.classes[class].methods.iter();
            let methods = methods.flat_map(|(name, own)| own.iter().map(move |it| (name, *it)));
            for (name, method) in methods {
                let above = lineage.classes[1..].iter();
                let above = above.filter_map(|class| self.classes[*class].methods.get(name));
                let arguments = declarations[method].arguments;
                let same = above.flatten().copied();
                let same = same.filter(|it| declarations[*it].arguments == arguments);
                let same: Vec<usize> = same.collect();
                let declaration = &mut declarations[method];
                declaration.fits_outside_types |= lineage.unseen != Unseen::Nothing;
                declaration.overrides.extend(same);
            }
        }
    }
}

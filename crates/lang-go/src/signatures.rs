//! Method identity is stricter than name and arity only where both signatures
//! have checked project declarations. Missing occurrences preserve source facts.

use crate::syntax::{field_text, named_children, names_declared, TypeKey, TypeRef};
use archmonitor_plugin_api::{LinkQuestion, LinkRequest, LinkUse, Site, SourceLinks};
use extract_common::DataTypes;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::path::Path;
use tree_sitter::Node;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Wrapper {
    Pointer,
    Slice,
    Variadic,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Slot {
    start: usize,
    end: usize,
    wrappers: Vec<Wrapper>,
    ty: TypeRef,
    token: usize,
}

impl Slot {
    fn read(mut ty: Node<'_>, variadic: bool, source: &str) -> Option<Self> {
        let mut wrappers = Vec::new();
        if variadic {
            wrappers.push(Wrapper::Variadic);
        }
        loop {
            match ty.kind() {
                "pointer_type" => wrappers.push(Wrapper::Pointer),
                "slice_type" => wrappers.push(Wrapper::Slice),
                "parenthesized_type" => {}
                "type_identifier" | "qualified_type" => break,
                _ => return None,
            }
            ty = ty.named_child(0)?;
        }
        let name = ty.child_by_field_name("name").unwrap_or(ty);
        Some(Self {
            start: name.start_byte(),
            end: name.end_byte(),
            wrappers,
            ty: TypeRef::read(ty, source)?,
            token: 0,
        })
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Signature(Vec<Option<Slot>>);

impl Signature {
    pub(crate) fn read(method: Node<'_>, source: &str) -> Self {
        let mut slots = Vec::new();
        for name in ["parameters", "result"] {
            let Some(list) = method.child_by_field_name(name) else {
                continue;
            };
            if list.kind() != "parameter_list" {
                slots.push(Slot::read(list, false, source));
                continue;
            }
            for parameter in named_children(list) {
                let variadic = parameter.kind() == "variadic_parameter_declaration";
                let ty = parameter.child_by_field_name("type");
                let slot = ty.and_then(|ty| Slot::read(ty, variadic, source));
                slots.extend(std::iter::repeat_n(slot, names_declared(parameter)));
            }
        }
        Self(slots)
    }

    pub(crate) fn bind(
        &mut self,
        path: &Path,
        types: Option<&mut Identities>,
        project_type: impl Fn(&TypeRef) -> Option<TypeKey>,
    ) {
        let Some(types) = types else {
            self.0.clear();
            return;
        };
        for slot in self.0.iter_mut().flatten() {
            slot.token = types.tokens.len();
            types.tokens.push(Token {
                site: Site::new(path, slot.start..slot.end),
                expected: project_type(&slot.ty),
                answer: OnceCell::new(),
            });
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn compatible(&self, other: &Self, types: Option<&Identities>) -> bool {
        let Some(types) = types else { return true };
        self.0.iter().zip(&other.0).all(|(a, b)| {
            let Some((a, b)) = a.as_ref().zip(b.as_ref()) else {
                return true;
            };
            let answers = types.check(a.token).zip(types.check(b.token));
            let Some((first, second)) = answers else {
                return true;
            };
            first == second && a.wrappers == b.wrappers
        })
    }
}

struct Token {
    site: Site,
    expected: Option<TypeKey>,
    answer: OnceCell<Option<usize>>,
}

pub(crate) struct Identities<'a> {
    links: &'a dyn SourceLinks,
    index: HashMap<Site, usize>,
    names: HashMap<TypeKey, Vec<Site>>,
    tokens: Vec<Token>,
}

impl<'a> Identities<'a> {
    pub(crate) fn new(
        sites: impl Iterator<Item = (TypeKey, Site)>,
        aliases: &mut Vec<Alias>,
        local_key: impl Fn(&Alias) -> Option<TypeKey>,
        links: &'a dyn SourceLinks,
    ) -> Self {
        let mut names = HashMap::<_, Vec<_>>::new();
        let mut index = HashMap::new();
        for (at, (key, site)) in sites.enumerate() {
            names.entry(key).or_default().push(site.clone());
            index.insert(site, at);
        }
        let alias_keys: std::collections::HashSet<_> =
            aliases.iter().map(|a| a.key.clone()).collect();
        aliases.retain(|a| {
            local_key(a).is_some_and(|key| names.contains_key(&key) || alias_keys.contains(&key))
        });
        let mut hops = Vec::new();
        for alias in aliases {
            names
                .entry(alias.key.clone())
                .or_default()
                .push(alias.site.clone());
            links.local_alias(&alias.site, &alias.rhs);
            hops.push((alias.site.clone(), alias.rhs.clone()));
        }
        DataTypes::include_aliases(&mut index, &hops, links);
        Self {
            links,
            index,
            names,
            tokens: Vec::new(),
        }
    }

    pub(crate) fn link_data<'k>(
        &self,
        data: &mut DataTypes,
        aliases: Vec<Alias>,
        with_methods: impl Iterator<Item = &'k TypeKey>,
    ) {
        let services: std::collections::HashSet<_> = with_methods
            .filter_map(|key| self.names.get(key))
            .flatten()
            .filter_map(|site| self.index.get(site))
            .collect();
        let mut hops = Vec::new();
        for alias in aliases {
            data.note_alias(&alias.site.file, &alias.key.1);
            if self
                .index
                .get(&alias.site)
                .is_some_and(|id| !services.contains(id))
            {
                hops.push((alias.site, alias.rhs));
            }
        }
        data.link_aliases(&hops, self.links);
    }

    /// Look up only slots used by a candidate match. Skip unrelated methods
    /// and pairs for which an assertion or a relationship already suffices.
    fn check(&self, at: usize) -> Option<usize> {
        let token = &self.tokens[at];
        *token.answer.get_or_init(|| {
            let expected = token.expected.as_ref().and_then(|key| self.names.get(key));
            let local = expected.is_some();
            let request =
                LinkRequest::new(&token.site, LinkUse::Type, LinkQuestion::Definition, local);
            let site = self.links.probe(request).unique()?;
            let identity = self.index.get(&site).copied();
            let matches = expected
                .is_none_or(|sites| sites.iter().any(|s| self.index.get(s).copied() == identity));
            if !matches || identity.is_none() {
                self.links.finish(request, false);
                return None;
            }
            identity
        })
    }
}

pub(crate) struct Alias {
    pub(crate) target: TypeRef,
    pub(crate) key: TypeKey,
    pub(crate) site: Site,
    pub(crate) rhs: Site,
}

/// A type alias denotes its target. A defined type with the same representation
/// has its own identity, and a pointer alias changes the argument shape.
pub(crate) fn aliases(root: Node<'_>, source: &str, package: &str, file: &Path) -> Vec<Alias> {
    let site = |token: Node<'_>| Site::new(file, token.byte_range());
    named_children(root)
        .into_iter()
        .filter(|n| n.kind() == "type_declaration")
        .flat_map(named_children)
        .filter(|ty| {
            ty.kind() == "type_alias" && ty.child_by_field_name("type_parameters").is_none()
        })
        .filter_map(|ty| {
            let value = ty.child_by_field_name("type")?;
            let target = match value.kind() {
                "type_identifier" => value,
                "qualified_type" => value.child_by_field_name("name")?,
                _ => return None,
            };
            Some(Alias {
                target: TypeRef::read(value, source)?,
                key: (package.to_owned(), field_text(ty, "name", source)?),
                site: site(ty.child_by_field_name("name")?),
                rhs: site(target),
            })
        })
        .collect()
}

//! Which declarations have a use.
//!
//! The source tells for each name which declarations it may stand for. Where an index knows
//! the name at the same place, the index decides.

use super::{
    around::Around,
    families::{Families, Use},
    UnusedFunction,
};
use crate::scip::{BoundScip, Place, Scip};
use archmonitor_plugin_api::{LinkQuestion, LinkRequest, LinkUse, Site};
use archmonitor_plugin_api::{NameUse, SourceFile, UsageFacts, UseTarget};
use std::collections::{HashMap, HashSet};

pub(super) struct Judge<'a> {
    files: &'a [SourceFile],
    tests: &'a HashSet<&'a std::path::Path>,
    facts: &'a UsageFacts,
    scip: &'a Scip,
    fallback_files: &'a HashSet<usize>,
    fallback_uses: &'a HashSet<(usize, usize, usize)>,
    record: Option<super::RecordUse<'a>>,
    places: &'a HashMap<usize, Vec<Place>>,
    by_name: HashMap<&'a str, Vec<usize>>,
    /// The declarations in each file, by where they start.
    in_file: HashMap<usize, Vec<usize>>,
    /// The declarations, and behind them the symbols of the index.
    families: Families,
    /// Whether the index knows each declaration. It has none that the build leaves out.
    is_indexed: Vec<bool>,
    /// What the index says about where each symbol is declared.
    origins: Vec<Origin>,
}

/// Where a symbol is declared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Origin {
    /// In no file that the index is about.
    #[default]
    Outside,
    /// At a place that changed since then.
    Lost,
    /// In the project, but not as one of the declarations: a type, a variable, or a method
    /// without a body.
    Other,
    Declaration(usize),
}

impl<'a> Judge<'a> {
    pub(super) fn new(
        files: &'a [SourceFile],
        tests: &'a HashSet<&'a std::path::Path>,
        facts: &'a UsageFacts,
        bound: &'a BoundScip<'_>,
        record: Option<super::RecordUse<'a>>,
    ) -> Self {
        let scip = bound.scip;
        let places = &bound.places;
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut in_file: HashMap<usize, Vec<usize>> = HashMap::new();
        let count = facts.declarations.len();
        let mut families = Families::new(count + scip.symbols.len());
        for (index, declaration) in facts.declarations.iter().enumerate() {
            by_name.entry(&declaration.name).or_default().push(index);
            in_file.entry(declaration.file).or_default().push(index);
            for overridden in &declaration.overrides {
                families.join(*overridden, index);
            }
        }
        for declarations in in_file.values_mut() {
            declarations.sort_by_key(|index| facts.declarations[*index].range.start);
        }
        let mut judge = Self {
            files,
            tests,
            facts,
            scip,
            fallback_files: &bound.fallback_files,
            fallback_uses: &bound.fallback_uses,
            record,
            places,
            by_name,
            in_file,
            families,
            is_indexed: vec![false; count],
            origins: vec![Origin::default(); scip.symbols.len()],
        };
        judge.link_symbols(bound);
        judge
    }

    /// The functions that nothing uses, in the order of their files.
    pub(super) fn unused(mut self) -> Vec<UnusedFunction> {
        for (index, declaration) in self.facts.declarations.iter().enumerate() {
            if declaration.is_entry_point {
                self.families.mark_used(index, Use::Production);
            }
        }
        let facts = self.facts;
        let mut read = HashSet::new();
        for (file, uses) in &facts.uses {
            self.read_uses(*file, uses);
            read.insert(*file);
        }
        // The index may be about files that no frontend reads.
        for file in self.places.keys().filter(|file| !read.contains(file)) {
            self.read_uses(*file, &[]);
        }
        let mut overriding: HashMap<usize, Vec<usize>> = HashMap::new();
        for index in 0..facts.declarations.len() {
            let family = self.families.find(index);
            overriding.entry(family).or_default().push(index);
        }
        let mut unused: Vec<usize> = Vec::new();
        for (index, declaration) in facts.declarations.iter().enumerate() {
            // The one that it overrides is reported for both.
            if declaration.overrides.is_empty() && self.families.usage(index) != Use::Production {
                unused.push(index);
            }
        }
        let place = |index: &usize| {
            let declaration = &facts.declarations[*index];
            (declaration.file, declaration.name_start)
        };
        unused.sort_by_key(place);
        unused
            .into_iter()
            .map(|index| {
                let family = self.families.find(index);
                self.describe(index, &overriding[&family])
            })
            .collect()
    }

    fn describe(&mut self, index: usize, family: &[usize]) -> UnusedFunction {
        let declarations = &self.facts.declarations;
        let declaration = &declarations[index];
        let file = &self.files[declaration.file];
        let before = &file.contents.as_bytes()[..declaration.name_start];
        let names = family
            .iter()
            .map(|index| declarations[*index].qualified_name());
        UnusedFunction {
            file: file.relative_path.clone(),
            language: file.language.clone(),
            line: before.iter().filter(|byte| **byte == b'\n').count() as u32 + 1,
            signature: declaration.signature(),
            names: names.collect(),
            needs_package: declaration.needs_package,
            separator: declaration.separator,
            in_test: declaration.in_test,
            test_only: self.families.usage(index) == Use::Test,
            ambiguous: self.families.usage(index) == Use::PossibleTest,
        }
    }

    /// Join each symbol with its declaration and with the symbols that it implements.
    fn link_symbols(&mut self, bound: &BoundScip<'_>) {
        let known = self.facts.declarations.iter().enumerate();
        let by_place: HashMap<(usize, usize, usize), usize> = known
            .map(|(index, it)| {
                (
                    (it.file, it.name_start, it.name_start + it.name.len()),
                    index,
                )
            })
            .collect();
        for (file, places) in self.places {
            for place in places.iter().filter(|place| place.is_definition) {
                let declaration = by_place.get(&(*file, place.start, place.end));
                self.define(place, declaration.filter(|_| place.has_name).copied());
            }
        }
        let relations: Vec<_> = bound.usage_relations().collect();
        let blocked = self.unpaired_families(bound, &relations);
        for (from, to) in relations {
            if matches!(self.origins[from], Origin::Declaration(d) if blocked.contains(&d)) {
                continue;
            }
            let (symbol, above) = (self.member(from), self.member(to));
            self.families.join(symbol, above);
            if self.origins[to] == Origin::Outside {
                // A library that knows the other one may call it.
                self.families.mark_used(symbol, Use::Production);
            }
        }
    }

    // Losing a relationship in one index must not make an unchanged override unused.
    fn unpaired_families(&self, bound: &BoundScip, relations: &[(usize, usize)]) -> HashSet<usize> {
        let Some(record) = self.record.filter(|_| bound.is_snapshot()) else {
            return HashSet::new();
        };
        let linked: HashSet<_> = relations
            .iter()
            .filter_map(|&(from, _)| match self.origins[from] {
                Origin::Declaration(d) => Some(d),
                _ => None,
            })
            .collect();
        let mut blocked = HashSet::new();
        for (i, decl) in self.facts.declarations.iter().enumerate() {
            let site = Site::new(
                &self.files[decl.file].relative_path,
                decl.name_start..decl.name_start + decl.name.len(),
            );
            let request =
                LinkRequest::new(&site, LinkUse::Usage, LinkQuestion::Implementations, false);
            if !record(request, linked.contains(&i)) {
                blocked.insert(i);
            }
        }
        blocked
    }

    /// Take over where the index says that a symbol is declared.
    fn define(&mut self, place: &Place, declaration: Option<usize>) {
        if let Some(declaration) = declaration {
            let symbol = self.member(place.symbol);
            self.families.join(declaration, symbol);
            self.is_indexed[declaration] = true;
        }
        let known = &mut self.origins[place.symbol];
        if matches!(known, Origin::Declaration(_)) {
            return;
        }
        *known = match (declaration, place.has_name) {
            (Some(declaration), _) => Origin::Declaration(declaration),
            (None, true) => Origin::Other,
            (None, false) => Origin::Lost,
        };
    }

    /// The number of a symbol among the families.
    fn member(&self, symbol: usize) -> usize {
        self.facts.declarations.len() + symbol
    }

    fn read_uses(&mut self, file: usize, uses: &[NameUse]) {
        let source = &self.files[file].contents;
        let places = self.places.get(&file).map_or(&[][..], Vec::as_slice);
        let mut uses: Vec<&NameUse> = uses.iter().collect();
        uses.sort_by_key(|name| name.start);
        let declared = self.in_file.get(&file).cloned().unwrap_or_default();

        let mut mentions = HashSet::new();
        let mut around = Around::new(&self.facts.declarations, &declared);
        for name in uses {
            let start = name.start as usize;
            let Some(text) = source.get(start..start + name.length as usize) else {
                continue;
            };
            if name.target == UseTarget::Mention {
                mentions.insert((start, start + text.len()));
                continue;
            }
            around.move_to(start);
            let first = places.partition_point(|place| place.start < start);
            let here = places[first..]
                .iter()
                .take_while(|place| place.start == start);
            let here = here.filter(|place| !place.is_definition && place.end == start + text.len());
            let is_known = self.agreed_target(here);
            self.use_by_source(file, name, text, is_known, &around.open);
        }

        let mut around = Around::new(&self.facts.declarations, &declared);
        let is_use =
            |place: &&Place| !place.is_definition && !mentions.contains(&(place.start, place.end));
        for place in places.iter().filter(is_use) {
            around.move_to(place.start);
            let member = self.member(place.symbol);
            let at = places.partition_point(|p| p.start < place.start);
            let here = places[at..].iter().take_while(|p| p.start == place.start);
            let definite =
                self.agreed_target(here.filter(|p| p.end == place.end && !p.is_definition));
            self.use_member(member, &around.open, file, definite);
        }
    }

    fn agreed_target<'b>(&mut self, mut places: impl Iterator<Item = &'b Place>) -> bool {
        let Some(first) = places.next() else {
            return false;
        };
        let target = self.families.find(self.member(first.symbol));
        first.has_name
            && self.is_decided_by(first.symbol)
            && places.all(|p| {
                p.has_name
                    && self.is_decided_by(p.symbol)
                    && self.families.find(self.member(p.symbol)) == target
            })
    }

    /// Whether the index says all about a use of this symbol, so that the source can add
    /// nothing.
    fn is_decided_by(&self, symbol: usize) -> bool {
        let last = self.scip.symbols[symbol].last.as_ref();
        match self.origins[symbol] {
            Origin::Declaration(declaration) => !self.facts.declarations[declaration].is_open,
            // The index may not say which methods implement one without a body.
            Origin::Other => !last.is_some_and(|last| last.is_method),
            Origin::Lost | Origin::Outside => false,
        }
    }

    /// Count what the source tells about a name. If the index knows the name, that is only
    /// of interest for the declarations that the index does not know.
    fn use_by_source(
        &mut self,
        file: usize,
        name: &NameUse,
        text: &str,
        is_known: bool,
        around: &[usize],
    ) {
        let named = match &name.target {
            UseTarget::Declarations(found) => found.iter().map(|it| *it as usize).collect(),
            _ => self.by_name.get(text).cloned().unwrap_or_default(),
        };
        self.record_use(file, name, text, named.len(), is_known);
        // An ambiguous call in a build using source fallback cannot establish
        // uses of namesakes in a different, independently verified build.
        let start = name.start as usize;
        let scoped = (self.fallback_files.contains(&file)
            || self
                .fallback_uses
                .contains(&(file, start, start + text.len())))
            && name.target == UseTarget::Unknown
            && named
                .iter()
                .any(|&i| self.facts.declarations[i].file == file);
        let definite = Use::confirmed(name, &named, self.facts);
        for index in named {
            if scoped && self.is_indexed[index] && self.facts.declarations[index].file != file {
                continue;
            }
            let declaration = &self.facts.declarations[index];
            let may_reach = declaration.fits_outside_types || name.target != UseTarget::Outside;
            let is_open = !(is_known && self.is_indexed[index]);
            if is_open && may_reach && declaration.takes(name.arguments) {
                self.use_member(index, around, file, definite);
            }
        }
    }

    fn record_use(
        &self,
        file: usize,
        name: &NameUse,
        text: &str,
        candidates: usize,
        is_known: bool,
    ) {
        if let Some(record) = self
            .record
            .filter(|_| candidates > 0 && name.target != UseTarget::Outside)
        {
            let start = name.start as usize;
            let site = archmonitor_plugin_api::Site::new(
                &self.files[file].relative_path,
                start..start + text.len(),
            );
            let local = candidates > 1 && matches!(name.target, UseTarget::Declarations(_));
            record(
                LinkRequest::new(&site, LinkUse::Usage, LinkQuestion::Definition, local),
                is_known,
            );
        }
    }

    /// Count a use, unless it is in the function itself or in one that overrides it.
    fn use_member(&mut self, member: usize, around: &[usize], file: usize, definite: bool) {
        let family = self.families.find(member);
        let is_own = |index: &usize| self.families.find(*index) == family;
        if around.iter().any(is_own) {
            return;
        }
        let test = self
            .tests
            .contains(self.files[file].relative_path.as_path())
            || around
                .iter()
                .any(|index| self.facts.declarations[*index].in_test);
        let usage = match (test, definite) {
            (false, _) => Use::Production,
            (true, true) => Use::Test,
            (true, false) => Use::PossibleTest,
        };
        self.families.mark_used(family, usage);
    }
}

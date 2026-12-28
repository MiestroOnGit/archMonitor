//! Which methods Java code declares and calls.
//!
//! A call counts for the method that it reaches and for no other one of its name, so
//! `order.total()` keeps no `Cart.total()` alive. The source tells the type of most
//! receivers: from the declaration of a variable, a field, a parameter, or the method that
//! returned it. Where it does not, as for the parameter of a lambda, the call may be one of
//! any method with that name.

mod bodies;
mod class_table;
mod declare;
mod project;
mod properties;
mod types;

use archmonitor_plugin_api::{LanguageId, SourceFile, UsageFacts};
use declare::{read_declarations, Unit};
use extract_common::usage::read_files;
use extract_common::{parse_source, JvmPeers, Tree};
use project::Project;

pub(crate) fn usage(files: &[SourceFile]) -> UsageFacts {
    let java = LanguageId::java();
    let units: Vec<Unit> = read_files(files, &java, |index, file| {
        parse(file).map(|tree| read_declarations(index, &file.contents, tree.root_node()))
    });
    let kotlin = JvmPeers::new(files, LanguageId::kotlin());
    let project = Project::new(units, kotlin);
    let mut uses = read_files(files, &java, |index, file| {
        let tree = parse(file)?;
        let unit = project.unit_of(index)?;
        Some((
            index,
            bodies::uses(&project, unit, &file.contents, tree.root_node()),
        ))
    });
    uses.extend(properties::property_uses(&project.declarations, files));
    UsageFacts {
        declarations: project.declarations,
        uses,
    }
}

fn parse(file: &SourceFile) -> Option<Tree> {
    parse_source(tree_sitter_java::LANGUAGE.into(), &file.contents).ok()
}

//! What Python code imports.

use extract_common::usage::{module_beside, Import, Imported, Place};
use extract_common::{node_text, Node};

pub(super) fn imports(place: &Place<'_, '_>) -> Vec<Import> {
    match place.node.kind() {
        "import_statement" => names(place)
            .map(|(module, alias)| match alias {
                Some(name) => Import::new(name, module, Imported::Module),
                // `import shop.cart` gives the file the name `shop`.
                None => {
                    let first = module[..1].to_vec();
                    Import::new(first[0].clone(), first, Imported::Module)
                }
            })
            .collect(),
        "import_from_statement" => {
            let Some((module, is_ours)) = module_of(place) else {
                return Vec::new();
            };
            let from = |import: Import| Import { is_ours, ..import };
            let items = names(place).map(|(item, alias)| {
                let item = item.join(".");
                let name = alias.unwrap_or_else(|| item.clone());
                from(Import::new(
                    name,
                    module.clone(),
                    Imported::ItemOrModule(item),
                ))
            });
            let mut found: Vec<Import> = items.collect();
            let children = place
                .node
                .named_children(&mut place.node.walk())
                .collect::<Vec<_>>();
            if children.iter().any(|it| it.kind() == "wildcard_import") {
                found.push(from(Import::everything(module.clone())));
            }
            found
        }
        _ => Vec::new(),
    }
}

/// The dotted names behind `import`, each with its other name.
fn names<'a>(place: &'a Place<'_, '_>) -> impl Iterator<Item = (Vec<String>, Option<String>)> + 'a {
    let mut cursor = place.node.walk();
    let names = place.node.children_by_field_name("name", &mut cursor);
    let names: Vec<Node<'_>> = names.collect();
    names.into_iter().filter_map(|name| {
        let alias = name.child_by_field_name("alias");
        let alias = alias.map(|it| node_text(it, place.source).to_string());
        let path = parts(
            name.child_by_field_name("name").unwrap_or(name),
            place.source,
        );
        (!path.is_empty()).then(|| (path.into_iter().map(str::to_string).collect(), alias))
    })
}

/// The module behind `from`, and whether it is a relative one.
fn module_of(place: &Place<'_, '_>) -> Option<(Vec<String>, bool)> {
    let name = place.node.child_by_field_name("module_name")?;
    if name.kind() != "relative_import" {
        let module = parts(name, place.source).into_iter();
        return Some((module.map(str::to_string).collect(), false));
    }
    let children = name.named_children(&mut name.walk()).collect::<Vec<_>>();
    let path = children.iter().find(|it| it.kind() == "dotted_name");
    let path = path.map_or_else(Vec::new, |path| parts(*path, place.source));
    let dots = node_text(name, place.source)
        .bytes()
        .take_while(|it| *it == b'.');
    Some((module_beside(place.file, dots.count() - 1, &path), true))
}

/// The names of `shop.cart`.
fn parts<'a>(name: Node<'_>, source: &'a str) -> Vec<&'a str> {
    let parts = name.named_children(&mut name.walk()).collect::<Vec<_>>();
    parts.into_iter().map(|it| node_text(it, source)).collect()
}

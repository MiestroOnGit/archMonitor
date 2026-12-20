use archmonitor_core::ArchGraph;
use archmonitor_plugin_api::PackageId;

pub fn attach_children(graph: &mut ArchGraph) {
    let parents: Vec<(PackageId, PackageId)> = graph
        .packages
        .values()
        .filter_map(|pkg| pkg.parent.clone().map(|parent| (parent, pkg.id.clone())))
        .collect();
    for (parent, child) in parents {
        add_child(graph, parent, child);
    }
}

fn add_child(graph: &mut ArchGraph, parent: PackageId, child: PackageId) {
    let Some(pkg) = graph.packages.get_mut(&parent) else {
        return;
    };
    if !pkg.children.contains(&child) {
        pkg.children.push(child);
    }
}

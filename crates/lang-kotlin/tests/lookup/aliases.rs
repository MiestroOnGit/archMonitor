use super::{at, extract, extract_with, Links};

#[test]
fn transparent_aliases_select_one_copy_for_data_and_contracts() {
    let files = [
        ("one/A.kt","package api\ninterface Port\ndata class Value(val x: Int)\nclass Duration\n"),
        ("two/B.kt","package api\ninterface Port\nclass Value\n"),
        ("app/App.kt","package app\ntypealias Config = api.Value\ntypealias Settings = Config\ntypealias Client = api.Port\nclass App(a: List<Settings>, b: Duration) : Client\n"),
    ];
    let app = files[2];
    let mut links = Links::default();
    for name in ["Value", "Port", "Duration"] {
        links
            .definitions
            .insert(at(app, name, 0), at(files[0], name, 0));
    }
    for alias in ["Config", "Settings", "Client"] {
        links
            .definitions
            .insert(at(app, alias, 1), at(app, alias, 0));
    }
    let facts = extract_with(&files, Some(&links));
    assert_eq!(facts.injections[0].collaborators, ["Duration"]);
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);
    links
        .definitions
        .insert(at(app, "Config", 1), at(app, "Settings", 0));
    let facts = extract_with(&files, Some(&links));
    assert_eq!(
        facts.injections[0].collaborators,
        ["List<Settings>", "Duration"]
    );
}

#[test]
fn an_expanded_type_alias_import_points_at_the_file_declaring_the_alias() {
    let files = [
        (
            "api/Models.kt",
            "package api\ndata class Plan(val id: Int)\n",
        ),
        (
            "facade/Store.kt",
            "package facade\ntypealias Goods = api.Plan\n",
        ),
        (
            "app/App.kt",
            "package app\nimport facade.Goods\nclass App(x: Goods)\n",
        ),
    ];
    let mut links = Links::default();
    let plan = at(files[0], "Plan", 0);
    links
        .definitions
        .insert(at(files[2], "Goods", 0), plan.clone());
    let edge = |links: &Links| {
        extract_with(&files, Some(links))
            .edges
            .into_iter()
            .find(|edge| edge.raw_target == "facade.Goods")
            .unwrap()
            .to_file
    };
    assert_eq!(edge(&links), None);
    links.definitions.insert(at(files[1], "Plan", 0), plan);
    assert_eq!(edge(&links), Some(files[1].0.into()));
}

#[test]
fn qualified_alias_references_require_index_evidence() {
    let files = [
        ("api/Models.kt", "package shop.api\nclass Plan\n"),
        (
            "facade/Types.kt",
            "package shop.facade\ntypealias Goods = shop.api.Plan\n",
        ),
        (
            "app/App.kt",
            "package app\nclass App(val goods: shop.facade.Goods)\n",
        ),
    ];
    let mut links = Links::default();
    let plain = extract(&files);
    assert!(plain
        .edges
        .iter()
        .all(|e| e.raw_target != "shop.facade.Goods"));
    assert_eq!(extract_with(&files, Some(&links)), plain);
    links
        .definitions
        .insert(at(files[2], "Goods", 0), at(files[1], "Goods", 0));
    let result = extract_with(&files, Some(&links));
    let edge = result
        .edges
        .into_iter()
        .find(|e| e.raw_target == "shop.facade.Goods")
        .unwrap();
    assert_eq!(edge.to_file, Some(files[1].0.into()));
}

#[test]
fn a_link_selects_the_correct_alias_in_duplicate_source_sets() {
    let files = [
        ("a/A.kt", "package one\ninterface One\n"),
        ("b/B.kt", "package two\ninterface Two\n"),
        ("a/Alias.kt", "package facade\ntypealias Api = one.One\n"),
        ("b/Alias.kt", "package facade\ntypealias Api = two.Two\n"),
        (
            "app/App.kt",
            "package app\nimport facade.Api\nclass App : Api\n",
        ),
    ];
    let mut links = Links::default();
    links
        .definitions
        .insert(at(files[4], "Api", 1), at(files[2], "Api", 0));
    links
        .definitions
        .insert(at(files[2], "One", 0), at(files[0], "One", 0));
    let facts = extract_with(&files, Some(&links));
    assert_eq!(facts.implementations[0].contract, facts.types[0].id);
    assert!(links.required.lock().unwrap().is_empty());
    links.definitions.remove(&at(files[2], "One", 0));
    assert_eq!(
        extract_with(&files, Some(&links)).implementations,
        extract(&files).implementations
    );
    assert_eq!(
        links.required.lock().unwrap().as_slice(),
        [at(files[4], "Api", 1)]
    );
}

#[test]
fn a_star_import_can_select_a_different_source_set() {
    let files = [
        ("a/A.kt", "package one\ninterface Api\n"),
        ("b/B.kt", "package two\ninterface Api\n"),
        (
            "app/App.kt",
            "package app\nimport one.*\nimport two.*\nclass App : Api\n",
        ),
    ];
    let mut links = Links::default();
    let _ = extract_with(&files, Some(&links));
    assert_eq!(
        links.required.lock().unwrap().as_slice(),
        [at(files[2], "Api", 0)]
    );
    links.required.lock().unwrap().clear();
    links
        .definitions
        .insert(at(files[2], "Api", 0), at(files[1], "Api", 0));
    let facts = extract_with(&files, Some(&links));
    assert_eq!(facts.implementations[0].contract, facts.types[1].id);
}

use super::{edges, extract, extract_with, implementors, pair, Site, SourceLinks};
use std::path::{Path, PathBuf};

const BASE: &str = "package repo\ntype Base struct{}\nfunc (Base) Submit() {}\n";
const TIME: &str = "package repo\ntype Time struct{}\n";
const APP: &str = r#"package api
import time "example.org/shop/impl/v2"
type Sender interface{ Submit() }
type Client struct{ time.Base }
var _ Sender = (*time.Base)(nil)
func NewClient(t time.Time) Client { return Client{} }
"#;

fn site(path: &str, source: &str, name: &str) -> Site {
    let start = source.find(name).unwrap();
    Site::new(Path::new(path), start..start + name.len())
}

struct Links {
    import: Site,
    targets: Vec<Site>,
}
impl SourceLinks for Links {
    fn definition(&self, name: &Site) -> Option<Site> {
        (name == &site("api/api.go", APP, "Time")).then(|| site("impl/time.go", TIME, "Time"))
    }

    fn declarations(&self, path: &Site) -> Vec<Site> {
        assert_eq!(path, &self.import);
        self.targets.clone()
    }

    fn module_file(&self, _: &Site) -> Option<PathBuf> {
        panic!("the import names a package")
    }

    fn implementation_targets(&self, _: &Site) -> Vec<Site> {
        Vec::new()
    }
}

#[test]
fn package_clauses_identify_one_import_even_when_the_path_has_a_version_suffix() {
    let files = [
        ("impl/base.go", BASE),
        ("impl/time.go", TIME),
        ("api/api.go", APP),
        ("other/base.go", BASE),
    ];
    let plain = extract(&files);
    let mut links = Links {
        import: site("api/api.go", APP, "example.org/shop/impl/v2"),
        targets: vec![
            site("impl/base.go", BASE, "repo"),
            site("impl/time.go", TIME, "repo"),
        ],
    };
    let facts = extract_with("", &files, Some(&links));
    assert!(plain.edges.is_empty());
    assert_eq!(edges(&facts), [pair("api", "impl")]);
    assert!(facts.edges[0].to_file.is_none());
    assert!(implementors(&facts, "api.Sender").contains(&"api.Client".to_string()));
    assert!(plain.injections[0].collaborators.is_empty());
    assert_eq!(facts.injections[0].collaborators, ["time.Time"]);
    links.targets.push(site("other/base.go", BASE, "repo"));
    assert!(extract_with("", &files, Some(&links)).edges.is_empty());
    links.targets = vec![site("impl/base.go", BASE, "Base")];
    assert!(extract_with("", &files, Some(&links)).edges.is_empty());
}

#[test]
fn blank_and_dot_imports_can_refer_to_a_local_package() {
    for name in ["_", "."] {
        let app = format!("package api\nimport {name} `shop/v2`\n");
        let files = [("api/api.go", app.as_str()), ("impl/base.go", BASE)];
        let links = Links {
            import: site("api/api.go", &app, "shop/v2"),
            targets: vec![site("impl/base.go", BASE, "repo")],
        };
        let facts = extract_with("", &files, Some(&links));
        assert_eq!(edges(&facts), [pair("api", "impl")]);
    }
}

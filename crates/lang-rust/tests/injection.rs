#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use extract::extract_root;
use project::{write_crate, TempProject};

#[test]
fn counts_new_and_from_injection_and_ignores_struct_fields() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "demo",
        &[(
            "src/lib.rs",
            r#"
pub struct Repo;
pub struct Clock;
pub struct Service {
    repo: Repo,
    clock: Clock,
}

impl Service {
    pub fn new(repo: Repo, clock: Clock) -> Self {
        Self { repo, clock }
    }

    pub fn from_parts(repo: Repo) -> Self {
        Self { repo, clock: Clock }
    }

    pub fn helper(extra: Repo) {
        let _ = extra;
    }
}
"#,
        )],
    );

    let facts = extract_root(&project.root);
    let service = facts
        .types
        .iter()
        .find(|ty| ty.name == "Service")
        .expect("Service");
    let injections: Vec<_> = facts
        .injections
        .iter()
        .filter(|item| item.type_id == service.id)
        .collect();
    assert_eq!(injections.len(), 2, "injections: {injections:?}");
    assert!(injections.iter().any(|item| item.collaborator_count == 2));
    assert!(injections.iter().any(|item| item.collaborator_count == 1));
    assert!(injections
        .iter()
        .all(|item| item.collaborator_count != 0 || item.collaborators.is_empty()));
}

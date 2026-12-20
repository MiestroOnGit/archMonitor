#[path = "harness/extract.rs"]
mod extract;
#[path = "harness/project.rs"]
mod project;

use extract::extract_root;
use project::{write_crate, TempProject};

#[test]
fn extracts_function_metrics() {
    let project = TempProject::new();
    write_crate(
        &project.root,
        "metrics",
        &[(
            "src/lib.rs",
            "pub fn work(n: i32) -> i32 { if n > 0 && n < 3 { n } else { 0 } }\n",
        )],
    );
    let facts = extract_root(&project.root);
    let function = facts
        .functions
        .iter()
        .find(|item| item.name == "work")
        .expect("work");
    assert!(function.cyclomatic_complexity >= 3);
    assert!(function.nesting_depth >= 1);
}

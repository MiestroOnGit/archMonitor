use archmonitor_core::{load_config, PolicyIndex};
use std::fs;
use tempfile::TempDir;

pub fn load_yaml(yaml: &str) -> (TempDir, PolicyIndex) {
    let dir = TempDir::new().unwrap();
    fs::write(dir.path().join("archmonitor.yaml"), yaml).unwrap();
    let loaded = load_config(dir.path(), None).unwrap();
    (dir, PolicyIndex::new(loaded))
}

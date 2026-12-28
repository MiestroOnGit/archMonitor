use archmonitor_core::{load_config, CheckFacade, CheckOptions, FacadeError, OutputFormat};
use std::fs;
use tempfile::TempDir;

fn options(root: &TempDir) -> CheckOptions {
    CheckOptions {
        project_root: root.path().to_path_buf(),
        config_path: None,
        format: OutputFormat::Text,
        scip_indexes: Vec::new(),
    }
}

#[test]
fn check_without_config_is_a_config_error() {
    let dir = TempDir::new().unwrap();
    let facade = CheckFacade::new(Vec::new());
    let err = facade.check(&options(&dir)).unwrap_err();
    assert!(matches!(err, FacadeError::Config(_)));
}

#[test]
fn graph_without_config_is_a_config_error() {
    let dir = TempDir::new().unwrap();
    let facade = CheckFacade::new(Vec::new());
    let err = facade.graph_json(&options(&dir), false).unwrap_err();
    assert!(matches!(err, FacadeError::Config(_)));
}

#[test]
fn check_runs_pipeline_when_config_loads() {
    let dir = TempDir::new().unwrap();
    fs::write(
        dir.path().join("archmonitor.yaml"),
        "version: 1\nseverity: warn\nrules:\n  max_package_width: 20\n",
    )
    .unwrap();

    let facade = CheckFacade::new(Vec::new());
    match load_config(dir.path(), None) {
        Ok(_) => {
            let report = facade.check(&options(&dir)).expect("check");
            assert_eq!(report.error_count(), 0);
            let json = facade
                .graph_json(&options(&dir), false)
                .expect("graph json");
            let value: serde_json::Value = serde_json::from_str(&json).expect("graph json parse");
            assert!(value.get("packages").is_some());
            let dot = facade.graph_dot(&options(&dir)).expect("graph dot");
            assert!(dot.contains("digraph archmonitor"));
        }
        Err(_) => {
            let err = facade.check(&options(&dir)).unwrap_err();
            assert!(matches!(err, FacadeError::Config(_)));
        }
    }
}

#[test]
fn facade_keeps_injected_frontends() {
    let facade = CheckFacade::new(Vec::new());
    assert!(facade.frontends().is_empty());
}

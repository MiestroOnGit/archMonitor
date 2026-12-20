use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct CrateTarget {
    pub crate_name: String,
    pub root_module: String,
    pub manifest_dir: PathBuf,
    pub root_file: PathBuf,
    pub kind: TargetKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Lib,
    Bin,
}

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("no archMonitor config found in {0}")]
    NotFound(PathBuf),
    #[error("failed to read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid config {path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("source root '{root}' in {path} does not exist")]
    MissingRoot { path: PathBuf, root: String },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConfigFormat {
    #[default]
    Yaml,
    Toml,
}

impl ConfigFormat {
    /// The preferred file name.
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Yaml => "archmonitor.yaml",
            Self::Toml => "archmonitor.toml",
        }
    }
}

/// Every config file name and its format. The first one found wins.
pub const CONFIG_FILES: &[(&str, ConfigFormat)] = &[
    ("archmonitor.yaml", ConfigFormat::Yaml),
    ("archmonitor.yml", ConfigFormat::Yaml),
    ("archmonitor.toml", ConfigFormat::Toml),
];

/// The first config file in `dir`.
pub(crate) fn config_in(dir: &Path) -> Option<(PathBuf, ConfigFormat)> {
    CONFIG_FILES
        .iter()
        .map(|(name, format)| (dir.join(name), *format))
        .find(|(path, _)| path.is_file())
}

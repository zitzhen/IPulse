use std::path::{Path, PathBuf};

use directories::ProjectDirs;

use crate::error::{IpulseError, Result};

/// Standard filesystem paths used by IPulse CLI and GUI.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub history_file: PathBuf,
    pub lock_file: PathBuf,
}

impl AppPaths {
    /// Resolve OS-standard application paths, optionally overriding the config file path.
    pub fn resolve(config_override: Option<&Path>) -> Result<Self> {
        let project_dirs = ProjectDirs::from("studio", "zit", "ipulse").ok_or_else(|| {
            IpulseError::Config("could not determine OS config/data directories".into())
        })?;

        let default_config_dir = project_dirs.config_dir().to_path_buf();
        let data_dir = project_dirs.data_local_dir().to_path_buf();

        let (config_dir, config_file) = match config_override {
            Some(path) => {
                let dir = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                (dir, path.to_path_buf())
            }
            None => (default_config_dir.clone(), default_config_dir.join("config.toml")),
        };

        let history_file = data_dir.join("history.jsonl");
        let lock_file = data_dir.join("ipulse-gui.lock");

        Ok(Self {
            config_dir,
            data_dir,
            config_file,
            history_file,
            lock_file,
        })
    }

    /// Ensure configuration and data parent directories exist.
    pub fn ensure_dirs(&self) -> Result<()> {
        std::fs::create_dir_all(&self.config_dir)?;
        std::fs::create_dir_all(&self.data_dir)?;
        Ok(())
    }
}

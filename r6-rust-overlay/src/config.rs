use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub exporter_path: PathBuf,
    pub default_output_dir: PathBuf,
    pub generate_images: bool,
    pub use_database: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            exporter_path: PathBuf::from("recexport.exe"),
            default_output_dir: PathBuf::from("processed_output"),
            generate_images: true,
            use_database: true,
        }
    }
}

impl AppConfig {
    pub fn load_or_default(path: Option<&Path>) -> Self {
        let candidate = path.unwrap_or_else(|| Path::new("config.toml"));
        if candidate.exists() {
            if let Ok(content) = std::fs::read_to_string(candidate) {
                if let Ok(cfg) = toml::from_str::<AppConfig>(&content) {
                    return cfg;
                }
            }
        }
        Self::default()
    }
}

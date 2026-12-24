use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RuntimeConfig {
    pub replay_dir: PathBuf,
    pub exporter_path: PathBuf,
    pub output_dir: PathBuf,
    pub database_path: PathBuf,
}

impl RuntimeConfig {
    pub fn load_or_create(config_dir: &Path, app_data_dir: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(config_dir)
            .map_err(|error| format!("Could not create config directory: {error}"))?;
        let config_path = config_dir.join("replay-service.json");

        let mut config = if config_path.exists() {
            let contents = std::fs::read_to_string(&config_path).map_err(|error| {
                format!(
                    "Could not read replay service config {}: {error}",
                    config_path.display()
                )
            })?;
            serde_json::from_str::<Self>(&contents).map_err(|error| {
                format!(
                    "Could not parse replay service config {}: {error}",
                    config_path.display()
                )
            })?
        } else {
            let config = Self::defaults(app_data_dir);
            let contents = serde_json::to_string_pretty(&config)
                .map_err(|error| format!("Could not serialize replay service config: {error}"))?;
            std::fs::write(&config_path, contents).map_err(|error| {
                format!(
                    "Could not write replay service config {}: {error}",
                    config_path.display()
                )
            })?;
            config
        };

        config.replay_dir = resolve_path(config_dir, config.replay_dir);
        config.exporter_path = resolve_path(config_dir, config.exporter_path);
        config.output_dir = resolve_path(config_dir, config.output_dir);
        config.database_path = resolve_path(config_dir, config.database_path);
        // Installed builds ship recexport.exe next to the watcher executable.
        // Fall back to it when a saved config points at a missing development path.
        if !config.exporter_path.is_file() {
            if let Some(bundled) = bundled_exporter_path() {
                config.exporter_path = bundled;
            }
        }
        if !config.replay_dir.is_dir() {
            if let Some(discovered) = discover_replay_dir() {
                config.replay_dir = discovered;
            }
        }
        config.validate()?;
        Ok(config)
    }

    fn defaults(app_data_dir: &Path) -> Self {
        let output_dir = app_data_dir.join("processed_output");
        let replay_dir = discover_replay_dir().unwrap_or_else(|| {
            PathBuf::from(
                r"C:\Program Files (x86)\Steam\steamapps\common\Tom Clancy's Rainbow Six Siege\MatchReplay",
            )
        });
        let exporter_path = bundled_exporter_path().unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join(r"..\r6-rust-overlay\recexport.exe")
        });
        Self {
            replay_dir,
            exporter_path,
            database_path: output_dir.join("r6_replays.db"),
            output_dir,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !self.replay_dir.is_dir() {
            return Err(format!(
                "Replay directory does not exist: {}",
                self.replay_dir.display()
            ));
        }
        if !self.exporter_path.is_file() {
            return Err(format!(
                "Exporter executable does not exist: {}",
                self.exporter_path.display()
            ));
        }
        std::fs::create_dir_all(&self.output_dir).map_err(|error| {
            format!(
                "Could not create output directory {}: {error}",
                self.output_dir.display()
            )
        })?;
        if let Some(parent) = self.database_path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "Could not create database directory {}: {error}",
                    parent.display()
                )
            })?;
        }
        Ok(())
    }
}

fn resolve_path(base: &Path, path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        base.join(path)
    }
}

fn bundled_exporter_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let candidate = exe.parent()?.join("recexport.exe");
    candidate.is_file().then_some(candidate)
}

fn discover_replay_dir() -> Option<PathBuf> {
    const SUFFIX: &str = r"steamapps\common\Tom Clancy's Rainbow Six Siege\MatchReplay";
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files (x86)\Steam\").join(SUFFIX),
        PathBuf::from(r"C:\Program Files\Steam\").join(SUFFIX),
        PathBuf::from(
            r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\games\Tom Clancy's Rainbow Six Siege\MatchReplay",
        ),
    ];
    for steam_root in [
        PathBuf::from(r"C:\Program Files (x86)\Steam"),
        PathBuf::from(r"C:\Program Files\Steam"),
    ] {
        let vdf = steam_root.join(r"steamapps\libraryfolders.vdf");
        if let Ok(contents) = std::fs::read_to_string(vdf) {
            for line in contents.lines() {
                let trimmed = line.trim();
                if !trimmed.starts_with("\"path\"") {
                    continue;
                }
                let Some(start) = trimmed.find('"') else {
                    continue;
                };
                let rest = &trimmed[start + 1..];
                let Some(second) = rest.find('"') else {
                    continue;
                };
                let after_key = &rest[second + 1..];
                let Some(value_start) = after_key.find('"') else {
                    continue;
                };
                let after_open = &after_key[value_start + 1..];
                let Some(value_end) = after_open.find('"') else {
                    continue;
                };
                let value = after_open[..value_end].replace("\\\\", "\\");
                if !value.is_empty() {
                    candidates.push(PathBuf::from(value).join(SUFFIX));
                }
            }
        }
    }
    candidates.into_iter().find(|path| path.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEST_DIR: AtomicU64 = AtomicU64::new(0);

    fn test_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "statsnt-runtime-config-{}-{}",
            std::process::id(),
            NEXT_TEST_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("temporary directory should be created");
        path
    }

    #[test]
    fn relative_paths_are_resolved_from_the_config_directory() {
        let root = test_dir();
        let config_dir = root.join("config");
        let app_data_dir = root.join("data");
        std::fs::create_dir_all(config_dir.join("replays")).expect("replay directory");
        let exporter = config_dir.join("recexport.exe");
        std::fs::write(&exporter, b"not executed").expect("fake exporter path");
        std::fs::write(
            config_dir.join("replay-service.json"),
            serde_json::json!({
                "replay_dir": "replays",
                "exporter_path": "recexport.exe",
                "output_dir": "output",
                "database_path": "database\\replays.db"
            })
            .to_string(),
        )
        .expect("config file");

        let config = RuntimeConfig::load_or_create(&config_dir, &app_data_dir)
            .expect("valid relative paths should load");
        assert_eq!(config.replay_dir, config_dir.join("replays"));
        assert_eq!(config.exporter_path, exporter);
        assert_eq!(config.output_dir, config_dir.join("output"));
        assert_eq!(
            config.database_path,
            config_dir.join(r"database\replays.db")
        );
        std::fs::remove_dir_all(root).expect("temporary config files removed");
    }
}

//! Non-secret settings, kept in %APPDATA%\AnimationSpoofer\config.json.
//! Secrets never go here; see secrets.rs.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_PORT: u16 = 38074;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub port: u16,
    pub uploads_per_minute: u32,
    pub workers: u32,
    pub rights_accepted: bool,
    /// Used for "my account" uploads when the API key's owner can't be read.
    pub user_id_override: Option<u64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            uploads_per_minute: 60,
            workers: 3,
            rights_accepted: false,
            user_id_override: None,
        }
    }
}

impl Config {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("AnimationSpoofer").join("config.json")
    }

    pub fn load(path: &Path) -> Config {
        let mut cfg: Config = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        cfg.clamp();
        cfg
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    pub fn clamp(&mut self) {
        if self.port < 1024 {
            self.port = DEFAULT_PORT;
        }
        self.uploads_per_minute = self.uploads_per_minute.clamp(1, 600);
        self.workers = self.workers.clamp(1, 8);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_and_load_roundtrip_with_clamping() {
        let dir = std::env::temp_dir().join(format!("anim-spoofer-cfg-{}", std::process::id()));
        let path = dir.join("config.json");
        let cfg = Config { uploads_per_minute: 99999, rights_accepted: true, ..Default::default() };
        cfg.save(&path).unwrap();
        let loaded = Config::load(&path);
        assert!(loaded.rights_accepted);
        assert_eq!(loaded.uploads_per_minute, 600);
        assert_eq!(loaded.port, DEFAULT_PORT);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn bad_file_gives_defaults() {
        let dir = std::env::temp_dir().join(format!("anim-spoofer-cfg-bad-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(&path, "{not json").unwrap();
        let loaded = Config::load(&path);
        assert!(!loaded.rights_accepted);
        std::fs::remove_dir_all(dir).ok();
    }
}

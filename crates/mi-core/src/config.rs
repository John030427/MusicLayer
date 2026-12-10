//! Local configuration: atomic writes, corruption recovery, schema versioning (ARCHITECTURE §5.5).
//! Never stores account data or listening history.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::selection::{SelectionPolicy, SelectionRule};

pub const SCHEMA_VERSION: u32 = 1;
/// Avoids the ports of WNP's built-in adapters (8974, 6534, 5468, 8698).
pub const DEFAULT_ADAPTER_PORT: u16 = 7391;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AdapterConfig {
    pub port: u16,
    /// Added to the built-in allowlist (e.g. an unpacked dev build of the extension).
    pub extra_allowed_origins: Vec<String>,
}

impl Default for AdapterConfig {
    fn default() -> Self {
        AdapterConfig { port: DEFAULT_ADAPTER_PORT, extra_allowed_origins: Vec::new() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SourceConfig {
    pub rule: SelectionRule,
    pub allow_non_apple_sources: bool,
}

impl SourceConfig {
    pub fn policy(&self) -> SelectionPolicy {
        SelectionPolicy { allow_non_apple_sources: self.allow_non_apple_sources }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub adapter: AdapterConfig,
    pub source: SourceConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig { schema_version: SCHEMA_VERSION, adapter: AdapterConfig::default(), source: SourceConfig::default() }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    Loaded,
    Missing,
    /// The file could not be parsed; it was moved aside and defaults are used.
    Corrupt {
        backup: PathBuf,
    },
    /// Written by a newer version. Defaults are used in memory and the file must not be overwritten.
    NewerSchema {
        found: u32,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialize error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("refusing to overwrite a config written by a newer version (schema {0})")]
    NewerSchema(u32),
}

pub fn load(path: &Path) -> Result<(AppConfig, LoadOutcome), ConfigError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((AppConfig::default(), LoadOutcome::Missing)),
        Err(e) => return Err(e.into()),
    };
    let value: Result<serde_json::Value, _> = serde_json::from_slice(&bytes);
    let found = value
        .as_ref()
        .ok()
        .and_then(|v| v.get("schema_version"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|v| u32::try_from(v).ok());
    if let Some(found) = found.filter(|v| *v > SCHEMA_VERSION) {
        return Ok((AppConfig::default(), LoadOutcome::NewerSchema { found }));
    }
    match value.and_then(serde_json::from_value::<AppConfig>) {
        Ok(cfg) => Ok((cfg, LoadOutcome::Loaded)),
        Err(_) => {
            let backup = backup_path(path);
            fs::rename(path, &backup)?;
            Ok((AppConfig::default(), LoadOutcome::Corrupt { backup }))
        }
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(format!(".corrupt-{ts}"));
    path.with_file_name(name)
}

/// Atomic save: temp file in the same directory, fsync, rename over the target.
pub fn save(path: &Path, cfg: &AppConfig) -> Result<(), ConfigError> {
    if let Ok((_, LoadOutcome::NewerSchema { found })) = load_peek(path) {
        return Err(ConfigError::NewerSchema(found));
    }
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let mut tmp_name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(format!(".tmp-{}", std::process::id()));
    let tmp = dir.join(tmp_name);
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(cfg)?)?;
        f.write_all(b"\n")?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// Like `load` but never moves files.
fn load_peek(path: &Path) -> Result<(Option<u32>, LoadOutcome), ConfigError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, LoadOutcome::Missing)),
        Err(e) => return Err(e.into()),
    };
    let found = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v.get("schema_version").and_then(serde_json::Value::as_u64))
        .and_then(|v| u32::try_from(v).ok());
    match found {
        Some(f) if f > SCHEMA_VERSION => Ok((Some(f), LoadOutcome::NewerSchema { found: f })),
        _ => Ok((found, LoadOutcome::Loaded)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let (cfg, outcome) = load(&dir.path().join("config.json")).unwrap();
        assert_eq!(outcome, LoadOutcome::Missing);
        assert_eq!(cfg, AppConfig::default());
        assert_eq!(cfg.adapter.port, DEFAULT_ADAPTER_PORT);
    }

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("config.json");
        let mut cfg = AppConfig::default();
        cfg.source.rule.preferred_browser = Some("Edge".into());
        cfg.adapter.port = 7400;
        save(&path, &cfg).unwrap();
        let (loaded, outcome) = load(&path).unwrap();
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(loaded, cfg);
        // No temp files left behind.
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn corrupt_file_is_backed_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, b"{not json").unwrap();
        let (cfg, outcome) = load(&path).unwrap();
        assert_eq!(cfg, AppConfig::default());
        let LoadOutcome::Corrupt { backup } = outcome else { panic!("expected corrupt") };
        assert!(backup.exists());
        assert!(!path.exists());
        assert_eq!(fs::read(backup).unwrap(), b"{not json");
    }

    #[test]
    fn wrong_types_count_as_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, br#"{"schema_version":1,"adapter":{"port":"x"}}"#).unwrap();
        assert!(matches!(load(&path).unwrap().1, LoadOutcome::Corrupt { .. }));
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, br#"{"schema_version":1,"adapter":{"port":7500}}"#).unwrap();
        let (cfg, outcome) = load(&path).unwrap();
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(cfg.adapter.port, 7500);
        assert_eq!(cfg.source, SourceConfig::default());
    }

    #[test]
    fn newer_schema_is_not_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, br#"{"schema_version":99}"#).unwrap();
        let (cfg, outcome) = load(&path).unwrap();
        assert_eq!(outcome, LoadOutcome::NewerSchema { found: 99 });
        assert_eq!(cfg, AppConfig::default());
        assert!(matches!(save(&path, &cfg), Err(ConfigError::NewerSchema(99))));
        assert_eq!(fs::read(&path).unwrap(), br#"{"schema_version":99}"#);
    }
}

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

/// Global hotkeys (PRD §5). Accelerator strings such as `Ctrl+Alt+Shift+Space`; `None` = not bound.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub toggle_play_pause: Option<String>,
    pub previous: Option<String>,
    pub next: Option<String>,
    pub toggle_island: Option<String>,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        HotkeyConfig {
            toggle_play_pause: Some("Ctrl+Alt+Shift+Space".into()),
            previous: Some("Ctrl+Alt+Shift+PageUp".into()),
            next: Some("Ctrl+Alt+Shift+PageDown".into()),
            toggle_island: None,
        }
    }
}

/// What the island shows when there is nothing to control (PRD §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdleBehavior {
    /// A short connection hint ("waiting for Apple Music").
    Hint,
    Hide,
}

/// What the island looks like when nobody hovers it (PRD §4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestStyle {
    /// A thin bar flush with the top edge of the screen; the pointer at the edge opens the controls.
    /// Default since user feedback (2026-12-10): always reachable, covers almost nothing.
    #[default]
    Strip,
    /// The collapsed island (title, cover, progress) below the top edge.
    Island,
    /// The strip while a maximized window is in front, the island otherwise.
    StripOverMaximized,
}

/// Island window (PRD F06, F20, §4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    pub enabled: bool,
    pub hover_expand: bool,
    pub hover_expand_ms: u32,
    pub hover_collapse_ms: u32,
    /// Replaces `handle_over_maximized` and `shrink_over_maximized` of earlier builds; files
    /// that saved those get the new default.
    pub rest: RestStyle,
    /// How long the pointer stays on the strip before the controls open.
    pub strip_hover_ms: u32,
    /// Hide while the foreground window is fullscreen (F20).
    pub hide_in_fullscreen: bool,
    pub when_idle: IdleBehavior,
    /// Monitor name as reported by the OS; `None` = primary. Falls back to primary when missing.
    pub monitor: Option<String>,
    /// Gap between the top of the work area and the island, in DIP.
    pub top_margin: u32,
}

impl Default for IslandConfig {
    fn default() -> Self {
        IslandConfig {
            enabled: true,
            hover_expand: true,
            hover_expand_ms: 180,
            hover_collapse_ms: 450,
            rest: RestStyle::Strip,
            strip_hover_ms: 300,
            hide_in_fullscreen: true,
            when_idle: IdleBehavior::Hint,
            monitor: None,
            top_margin: 6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub adapter: AdapterConfig,
    pub source: SourceConfig,
    pub hotkeys: HotkeyConfig,
    pub island: IslandConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            schema_version: SCHEMA_VERSION,
            adapter: AdapterConfig::default(),
            source: SourceConfig::default(),
            hotkeys: HotkeyConfig::default(),
            island: IslandConfig::default(),
        }
    }
}

/// `%APPDATA%\MusicIsland\config.json` on Windows, else `$XDG_CONFIG_HOME/music-island/config.json`
/// or `~/.config/music-island/config.json`. Shared by the desktop app and mi-probe.
pub fn default_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("MusicIsland").join("config.json");
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("music-island").join("config.json");
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    PathBuf::from(home).join(".config").join("music-island").join("config.json")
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
    fn files_from_before_hotkeys_and_island_get_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, br#"{"schema_version":1,"adapter":{"port":7400}}"#).unwrap();
        let (cfg, outcome) = load(&path).unwrap();
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(cfg.adapter.port, 7400);
        assert_eq!(cfg.hotkeys, HotkeyConfig::default());
        assert_eq!(cfg.island, IslandConfig::default());
        assert_eq!(cfg.hotkeys.toggle_play_pause.as_deref(), Some("Ctrl+Alt+Shift+Space"));
        assert_eq!(cfg.hotkeys.toggle_island, None, "PRD §5: unbound by default");
    }

    #[test]
    fn settings_saved_by_earlier_builds_get_the_new_rest_style() {
        // The first desktop build saved `handle_over_maximized`, the next `shrink_over_maximized`;
        // both are replaced by `rest`.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        for old in [
            br#"{"schema_version":1,"island":{"handle_over_maximized":true,"handle_hover_ms":400,"top_margin":10}}"#
                .as_slice(),
            br#"{"schema_version":1,"island":{"shrink_over_maximized":false,"top_margin":10}}"#.as_slice(),
        ] {
            fs::write(&path, old).unwrap();
            let (cfg, _) = load(&path).unwrap();
            assert_eq!(cfg.island.rest, RestStyle::Strip);
            assert_eq!(cfg.island.top_margin, 10, "other saved island settings are kept");
        }
        fs::write(&path, br#"{"schema_version":1,"island":{"rest":"island"}}"#).unwrap();
        assert_eq!(load(&path).unwrap().0.island.rest, RestStyle::Island, "a chosen style is kept");
        fs::write(&path, br#"{"schema_version":1,"island":{"rest":"strip_over_maximized"}}"#).unwrap();
        assert_eq!(load(&path).unwrap().0.island.rest, RestStyle::StripOverMaximized);
    }

    #[test]
    fn an_unbound_hotkey_stays_unbound() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut cfg = AppConfig::default();
        cfg.hotkeys.next = None;
        save(&path, &cfg).unwrap();
        assert_eq!(load(&path).unwrap().0.hotkeys.next, None);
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

//! Settings model, defaults and on-disk persistence.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::audio::AudioSource;
use crate::overlay::OverlayPosition;

/// User-configurable application settings, persisted as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Audio endpoint to capture; `None` means "follow active speakers".
    pub source: Option<AudioSource>,
    /// Whether recognized English text is translated into Russian.
    pub translate: bool,
    /// Subtitle font size in logical pixels.
    pub font_size: u32,
    /// Opacity of the preliminary (unfinalized) line.
    pub preliminary_opacity: f32,
    /// Anchor of the overlay on its monitor.
    pub position: OverlayPosition,
    /// Monitor identifier the overlay lives on; `None` means primary/default.
    pub monitor: Option<String>,
    /// Maximum number of finalized lines kept on screen.
    pub max_lines: usize,
    /// Seconds before a finalized line expires from the overlay.
    pub line_ttl_secs: u64,
    /// Translator worker threads.
    pub threads: usize,
    /// Prefer lower CPU usage over recognition quality.
    pub low_cpu: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: None,
            translate: true,
            font_size: 28,
            preliminary_opacity: 0.55,
            position: OverlayPosition::default(),
            monitor: None,
            max_lines: 3,
            line_ttl_secs: 12,
            threads: 2,
            low_cpu: false,
        }
    }
}

/// Absolute path of the persisted settings file.
pub fn settings_path(app: &AppHandle) -> PathBuf {
    app.path()
        .app_config_dir()
        .expect("failed to resolve app config directory")
        .join("settings.json")
}

/// Loads settings from `path`, falling back to defaults when missing or broken.
pub fn load(path: &Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Settings::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Saves `settings` to `path`, creating the parent directory if needed.
pub fn save(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(settings)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    std::fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let s = Settings::default();
        assert!(s.translate);
        assert_eq!(s.max_lines, 3);
        assert_eq!(s.line_ttl_secs, 12);
        assert_eq!(s.position, OverlayPosition::BottomCenter);
        assert_eq!(s.monitor, None);
        assert_eq!(s.font_size, 28);
        assert!((s.preliminary_opacity - 0.55).abs() < 1e-6);
        assert_eq!(s.threads, 2);
        assert!(!s.low_cpu);
        assert_eq!(s.source, None);
    }

    #[test]
    fn settings_roundtrip_through_file() {
        let dir = std::env::temp_dir().join(format!("tc-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let s = Settings {
            translate: false,
            font_size: 40,
            ..Settings::default()
        };
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = std::env::temp_dir().join("tc-no-such-settings.json");
        let _ = std::fs::remove_file(&path);
        assert_eq!(load(&path), Settings::default());
    }
}

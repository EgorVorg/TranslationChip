//! Shared application state managed by Tauri.

use std::sync::Mutex;

use crate::settings::Settings;

/// Application state held by the Tauri runtime.
///
/// Task 8 extends this with pipeline handles (capture, recognition, translation).
pub struct AppState {
    /// Currently active settings, guarded for cross-thread command access.
    pub settings: Mutex<Settings>,
}

impl AppState {
    /// Snapshot of the current settings.
    pub fn settings(&self) -> Settings {
        self.settings.lock().expect("settings mutex poisoned").clone()
    }

    /// Replaces the current settings.
    pub fn set_settings(&self, settings: Settings) {
        *self.settings.lock().expect("settings mutex poisoned") = settings;
    }
}

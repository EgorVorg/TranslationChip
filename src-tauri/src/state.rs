//! Shared application state managed by Tauri.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::asr::AsrWorker;
use crate::audio::{AudioSource, CaptureHandle};
use crate::settings::Settings;
use crate::subtitle::SubtitleHandle;
use crate::translate::TranslationHandle;

/// Lifecycle state of the audio capture pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureState {
    Stopped,
    Starting,
    Running,
    Error,
}

/// Snapshot of the capture pipeline state, serialized to the frontend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureStatus {
    pub state: CaptureState,
    pub source: Option<AudioSource>,
    pub message: Option<String>,
}

impl CaptureStatus {
    pub fn stopped() -> Self {
        Self {
            state: CaptureState::Stopped,
            source: None,
            message: None,
        }
    }

    pub fn starting(source: impl Into<AudioSource>) -> Self {
        Self {
            state: CaptureState::Starting,
            source: Some(source.into()),
            message: None,
        }
    }

    pub fn running(source: impl Into<AudioSource>) -> Self {
        Self {
            state: CaptureState::Running,
            source: Some(source.into()),
            message: None,
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            state: CaptureState::Error,
            source: None,
            message: Some(message.into()),
        }
    }
}

/// Whether `next` may replace `current`.
///
/// Error wins over a late Running: a capture thread can report Running after a
/// later failure (for example an ASR model load failure) has already set Error.
/// A real retry always goes through Starting first, and Stop still clears an
/// Error, so legitimate transitions are unaffected.
fn accept_status_transition(current: &CaptureStatus, next: &CaptureStatus) -> bool {
    !(current.state == CaptureState::Error && next.state == CaptureState::Running)
}

/// Shared capture status that notifies the frontend whenever it changes.
pub struct StatusInner {
    app: AppHandle,
    status: Mutex<CaptureStatus>,
}

impl StatusInner {
    /// Creates a shared status starting in the stopped state.
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            status: Mutex::new(CaptureStatus::stopped()),
        })
    }

    /// Replaces the current status and emits `capture-status`.
    pub fn set(&self, status: CaptureStatus) {
        {
            let mut current = self.status.lock().expect("capture status mutex poisoned");
            if !accept_status_transition(&current, &status) {
                return;
            }
            *current = status.clone();
        }
        let _ = self.app.emit("capture-status", &status);
    }

    /// Snapshot of the current status.
    pub fn get(&self) -> CaptureStatus {
        self.status
            .lock()
            .expect("capture status mutex poisoned")
            .clone()
    }
}

/// An open caption box editor session.
///
/// Records the monitor the editor is pinned to and whether the overlay and
/// main window were visible before the modal session hid them.
#[derive(Debug)]
#[allow(private_interfaces)] // The pinned monitor stays crate-internal.
pub struct EditorSession {
    /// Monitor the editor was opened on; edits are normalized against it.
    pub monitor: crate::overlay::MonitorDescriptor,
    /// Whether the overlay was visible when the editor opened.
    pub overlay_was_visible: bool,
    /// Whether the main window was visible when the editor opened.
    pub main_was_visible: bool,
}

/// Application state held by the Tauri runtime.
///
/// Owns the settings and every long-lived pipeline handle: capture, ASR,
/// subtitle actor and translation worker. The subtitle actor and translation
/// worker talk to each other; the ASR worker and capture thread are started
/// and stopped per capture session through this state.
pub struct AppState {
    /// Currently active settings, guarded for cross-thread command access.
    pub settings: Mutex<Settings>,
    /// Shared capture status, notified to the frontend on every change.
    pub status: Arc<StatusInner>,
    /// TinyASR worker thread.
    pub asr: AsrWorker,
    /// Handle to the subtitle actor.
    pub subtitle: SubtitleHandle,
    /// Handle to the translation worker; the subtitle actor owns the other
    /// clone.
    pub translation: TranslationHandle,
    /// Active capture thread, if any.
    pub capture: Mutex<Option<CaptureHandle>>,
    /// Open caption box editor session, if any.
    pub editor: Mutex<Option<EditorSession>>,
}

impl AppState {
    /// Snapshot of the current settings.
    pub fn settings(&self) -> Settings {
        self.settings
            .lock()
            .expect("settings mutex poisoned")
            .clone()
    }

    /// Replaces the current settings.
    pub fn set_settings(&self, settings: Settings) {
        *self.settings.lock().expect("settings mutex poisoned") = settings;
    }

    /// Takes ownership of the active capture handle, leaving `None` behind.
    pub fn take_capture(&self) -> Option<CaptureHandle> {
        self.capture.lock().expect("capture mutex poisoned").take()
    }

    /// Stores the handle of the newly started capture thread.
    pub fn set_capture(&self, capture: CaptureHandle) {
        *self.capture.lock().expect("capture mutex poisoned") = Some(capture);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::AudioSource;

    fn source() -> AudioSource {
        AudioSource {
            endpoint_id: "e1".into(),
            endpoint_name: "Speakers".into(),
            process_name: "Discord.exe".into(),
            pid: 10,
            display_name: "Discord".into(),
        }
    }

    #[test]
    fn capture_status_constructors() {
        assert_eq!(
            CaptureStatus::stopped(),
            CaptureStatus {
                state: CaptureState::Stopped,
                source: None,
                message: None,
            }
        );

        let s = source();
        let starting = CaptureStatus::starting(s.clone());
        assert_eq!(starting.state, CaptureState::Starting);
        assert_eq!(starting.source, Some(s.clone()));
        assert_eq!(starting.message, None);

        let running = CaptureStatus::running(s.clone());
        assert_eq!(running.state, CaptureState::Running);
        assert_eq!(running.source, Some(s));
        assert_eq!(running.message, None);

        let error = CaptureStatus::error("boom");
        assert_eq!(error.state, CaptureState::Error);
        assert_eq!(error.source, None);
        assert_eq!(error.message.as_deref(), Some("boom"));
    }

    #[test]
    fn stale_running_cannot_overwrite_an_error() {
        let error = CaptureStatus::error("ASR model load failed");
        let running = CaptureStatus::running(source());

        assert!(!accept_status_transition(&error, &running));
        assert!(accept_status_transition(
            &CaptureStatus::starting(source()),
            &running
        ));
        assert!(accept_status_transition(
            &running,
            &CaptureStatus::error("lost source")
        ));
        // Stop must still be able to clear an error.
        assert!(accept_status_transition(&error, &CaptureStatus::stopped()));
    }

    #[test]
    fn capture_status_serializes_snake_case() {
        let running = CaptureStatus::running(source());
        let json = serde_json::to_value(&running).unwrap();
        assert_eq!(json["state"], "running");
        assert_eq!(json["source"]["process_name"], "Discord.exe");
        assert!(json["message"].is_null());

        let error = serde_json::to_value(CaptureStatus::error("lost source")).unwrap();
        assert_eq!(error["state"], "error");
        assert_eq!(error["message"], "lost source");
        assert!(error["source"].is_null());

        for (state, expected) in [
            (CaptureState::Stopped, "stopped"),
            (CaptureState::Starting, "starting"),
            (CaptureState::Running, "running"),
            (CaptureState::Error, "error"),
        ] {
            assert_eq!(
                serde_json::to_value(state).unwrap(),
                serde_json::json!(expected)
            );
        }
    }
}

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, TryLockError};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::asr::AsrConfig;
use crate::audio::{self, AudioSource};
use crate::editor;
use crate::models::{self, ModelStatus};
use crate::overlay;
use crate::settings::{self, CaptionStyle, Settings};
use crate::state::{AppState, CaptureStatus};
use crate::subtitle::{SubtitleConfig, SubtitleSnapshot};

/// Serializes capture transitions so that concurrent start/stop commands
/// cannot interleave half-finished state changes.
static CAPTURE_LOCK: Mutex<()> = Mutex::new(());

/// Tries to reserve the capture pipeline without waiting.
///
/// The caption box editor holds this guard while it inserts its modal session
/// and hides the overlay, so a capture transition that was already accepted
/// cannot show the overlay after the session starts. Returns `Ok(None)` while
/// a start or stop holds the capture lock.
pub(crate) fn try_lock_capture() -> Result<Option<MutexGuard<'static, ()>>, String> {
    match CAPTURE_LOCK.try_lock() {
        Ok(guard) => Ok(Some(guard)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Poisoned(_)) => Err("capture operation lock poisoned".to_owned()),
    }
}

/// Capture state plus model availability, returned by [`get_status`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppStatus {
    pub capture: CaptureStatus,
    pub models: ModelStatus,
}

/// Directory where the models live, honoring `TRANSLATIONCHIP_MODELS_DIR`.
pub(crate) fn models_dir() -> PathBuf {
    models::resolve_models_dir(&models::default_app_data_dir())
}

/// Error for models that the current settings require but which are missing.
///
/// Speech recognition always needs the ASR and VAD models; the translation
/// model is only needed when translation is enabled.
fn required_models_error(status: &ModelStatus, translate: bool) -> Option<String> {
    let mut missing = Vec::new();
    if !status.asr {
        missing.push(models::ASR_MODEL_FILE);
    }
    if !status.vad {
        missing.push(models::VAD_MODEL_FILE);
    }
    if translate && !status.ct2 {
        missing.push(models::CT2_MODEL_DIR);
    }
    if missing.is_empty() {
        None
    } else {
        Some(format!(
            "Missing required models in {}: {}. Run scripts/prepare-models.ps1 to download them.",
            status.dir.display(),
            missing.join(", ")
        ))
    }
}

/// Shows or hides the subtitle overlay window.
#[tauri::command]
pub fn set_overlay_visible(app: AppHandle, visible: bool) -> Result<(), String> {
    if editor::session_open(&app) {
        return Err("Close the caption box editor first.".to_owned());
    }
    overlay::set_visible(&app, visible).map_err(|error| error.to_string())
}

/// Fits the overlay window to the content height measured by the overlay
/// webview and re-anchors it on its monitor.
///
/// This keeps wrapped sentences and the preliminary line visible; the backend
/// clamps the height to the selected monitor and fills in the width. In fixed
/// caption box mode the window keeps the configured box size, so the measured
/// content height is ignored.
#[tauri::command]
pub fn set_overlay_content_height(app: AppHandle, height: f64) -> Result<(), String> {
    let settings = app.state::<AppState>().settings();
    if settings.caption_style == CaptionStyle::FixedBox {
        return Ok(());
    }
    overlay::apply_overlay_size(&app, Some(height), settings.monitor.as_deref())
        .map_err(|error| error.to_string())?;
    overlay::apply_overlay_position(&app, settings.position, settings.monitor.as_deref())
        .map_err(|error| error.to_string())
}

/// Returns a snapshot of the current settings.
#[tauri::command]
pub fn get_settings(app: AppHandle) -> Settings {
    app.state::<AppState>().settings()
}

/// Enumerates applications with active audio sessions on all render endpoints.
///
/// WASAPI enumeration is blocking and touches COM, so it runs on Tauri's
/// blocking thread pool instead of the async runtime.
#[tauri::command]
pub async fn list_sources() -> Result<Vec<AudioSource>, String> {
    tauri::async_runtime::spawn_blocking(audio::list_sources)
        .await
        .map_err(|error| error.to_string())?
}

/// Lists the available monitors for the monitor selector in settings.
///
/// The primary monitor is identified by comparing each available monitor with
/// `primary_monitor()`. Enumeration failures are logged and yield an empty
/// list, leaving "Primary monitor" as the only choice.
#[tauri::command]
pub fn list_monitors(app: AppHandle) -> Vec<overlay::MonitorInfo> {
    let monitors = match app.available_monitors() {
        Ok(monitors) => monitors,
        Err(error) => {
            eprintln!("failed to enumerate monitors: {error}");
            return Vec::new();
        }
    };
    let primary = app.primary_monitor().ok().flatten();
    overlay::describe_monitors(&monitors, primary.as_ref())
}

/// Persists new settings, updates the shared state, applies the subtitle
/// configuration, lays out the overlay and notifies windows.
#[tauri::command]
pub fn set_settings(app: AppHandle, settings: Settings) -> Result<(), String> {
    if editor::session_open(&app) {
        return Err("Close the caption box editor first.".to_owned());
    }
    let path = settings::settings_path(&app);
    settings::save(&path, &settings).map_err(|error| error.to_string())?;
    let state = app.state::<AppState>();
    state.set_settings(settings.clone());
    state.subtitle.set_config(SubtitleConfig::from(&settings));
    overlay::apply_overlay_layout(&app, &settings).map_err(|error| error.to_string())?;
    app.emit("settings-updated", &settings)
        .map_err(|error| error.to_string())
}

/// Starts (or restarts) capture for `source` and shows the overlay.
///
/// Runs on the blocking pool because resolving the process, activating the
/// audio session and joining a previous capture thread can block.
#[tauri::command]
pub async fn start_capture(app: AppHandle, source: AudioSource) -> Result<(), String> {
    if editor::session_open(&app) {
        return Err("Close the caption box editor first.".to_owned());
    }
    tauri::async_runtime::spawn_blocking(move || start_capture_locked(&app, source))
        .await
        .map_err(|error| error.to_string())?
}

/// Stops capture, ends the ASR session and reports the stopped state.
#[tauri::command]
pub async fn stop_capture(app: AppHandle) -> Result<(), String> {
    if editor::session_open(&app) {
        return Err("Close the caption box editor first.".to_owned());
    }
    tauri::async_runtime::spawn_blocking(move || stop_capture_locked(&app))
        .await
        .map_err(|error| error.to_string())?
}

/// Returns the current capture status together with a fresh model check.
#[tauri::command]
pub fn get_status(app: AppHandle) -> AppStatus {
    let state = app.state::<AppState>();
    AppStatus {
        capture: state.status.get(),
        models: models::check(&models_dir()),
    }
}

/// Opens the models folder in Explorer, creating it first if necessary.
#[tauri::command]
pub fn open_models_folder() -> Result<(), String> {
    let dir = models_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;

    #[cfg(windows)]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|error| format!("failed to open {}: {error}", dir.display()))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        Err("opening the models folder is only supported on Windows".to_owned())
    }
}

/// Starts capture at application startup when the saved source is available
/// and the required models are present.
///
/// Returns whether capture was started. Failures are silent here: the caller
/// shows the settings window instead, and the command reports errors loudly
/// when the user starts capture explicitly.
pub(crate) fn auto_start_capture(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let settings = state.settings();
    let Some(source) = settings.source.clone() else {
        return false;
    };
    if required_models_error(&models::check(&models_dir()), settings.translate).is_some() {
        return false;
    }
    if audio::resolve_pid(&source).is_none() {
        return false;
    }
    start_capture_locked(app, source).is_ok()
}

fn start_capture_locked(app: &AppHandle, source: AudioSource) -> Result<(), String> {
    let _guard = CAPTURE_LOCK
        .lock()
        .map_err(|_| "capture operation lock poisoned".to_string())?;
    // A capture start may have been accepted before the editor opened and
    // waited for this lock. Re-check the session once the lock is held so it
    // cannot start, save settings, or show the overlay during the modal
    // session.
    if editor::session_open(app) {
        return Err("Close the caption box editor first.".to_owned());
    }
    let state = app.state::<AppState>();
    start_capture_inner(app, &state, source)
}

fn stop_capture_locked(app: &AppHandle) -> Result<(), String> {
    let _guard = CAPTURE_LOCK
        .lock()
        .map_err(|_| "capture operation lock poisoned".to_string())?;
    let state = app.state::<AppState>();
    stop_capture_inner(&state);
    Ok(())
}

/// Stops the active capture thread, if any, joins it and then ends the ASR
/// session.
///
/// The capture thread is joined before the ASR worker is told to stop so all
/// audio already accepted by the worker is drained into the finishing session
/// instead of being dropped. `AsrWorker::stop` is synchronous: it returns only
/// after the worker has finished the session and forwarded its final events,
/// so a caller can safely send `subtitle.reset()` or start a new session
/// afterwards without old final lines surfacing after the reset.
fn stop_capture_inner(state: &AppState) {
    if let Some(capture) = state.take_capture() {
        capture.stop();
    }
    state.asr.stop();
    state.status.set(CaptureStatus::stopped());
}

fn start_capture_inner(
    app: &AppHandle,
    state: &AppState,
    mut source: AudioSource,
) -> Result<(), String> {
    // A new start replaces any capture that is already running. The previous
    // ASR session is drained and finished here, before `subtitle.reset()`
    // below, so its final events are queued ahead of the reset.
    stop_capture_inner(state);

    let settings = state.settings();
    if let Some(error) = required_models_error(&models::check(&models_dir()), settings.translate) {
        state.status.set(CaptureStatus::error(error.clone()));
        return Err(error);
    }

    let Some(pid) = audio::resolve_pid(&source) else {
        let error = format!("{} is not running", source.process_name);
        state.status.set(CaptureStatus::error(error.clone()));
        return Err(error);
    };
    source.pid = pid;

    state.status.set(CaptureStatus::starting(source.clone()));
    state.subtitle.reset();
    // The sample preview is a frontend-only snapshot that is not part of the
    // subtitle actor's state, so `reset` alone may not clear it when the actor
    // is already empty. Emit an empty snapshot so starting a new capture
    // always removes leftover preview text before any real event arrives.
    let _ = app.emit(
        "subtitles",
        &SubtitleSnapshot {
            finals: Vec::new(),
            preliminary: None,
        },
    );
    // Wait for the worker to load the models and create the session before
    // starting capture. A corrupt or incompatible model then fails this
    // command instead of leaving a capture thread running without subtitles.
    if let Err(error) = state.asr.start(
        AsrConfig {
            low_cpu: settings.low_cpu,
            threads: settings.threads,
            beam: 4,
        },
        state.subtitle.tx(),
    ) {
        state.status.set(CaptureStatus::error(error.clone()));
        return Err(error);
    }

    let status = state.status.clone();
    let capture = match audio::start_capture(
        &source,
        state.asr.audio_tx(),
        Box::new(move |status_update| status.set(status_update)),
    ) {
        Ok(capture) => capture,
        Err(error) => {
            state.asr.stop();
            state.status.set(CaptureStatus::error(error.clone()));
            return Err(error);
        }
    };
    state.set_capture(capture);

    // Persist the source with the freshly resolved PID and notify windows. If
    // that fails, roll the capture back so a running pipeline never diverges
    // from the saved settings.
    let updated = {
        let mut settings = state.settings.lock().expect("settings mutex poisoned");
        settings.source = Some(source);
        settings.clone()
    };
    let started = settings::save(&settings::settings_path(app), &updated)
        .map_err(|error| format!("failed to save settings: {error}"))
        .and_then(|()| {
            state.set_settings(updated.clone());
            app.emit("settings-updated", &updated)
                .map_err(|error| error.to_string())
        })
        .and_then(|()| overlay::set_visible(app, true).map_err(|error| error.to_string()));
    if let Err(error) = started {
        stop_capture_inner(state);
        state.status.set(CaptureStatus::error(error.clone()));
        return Err(error);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn model_status(asr: bool, vad: bool, ct2: bool) -> ModelStatus {
        ModelStatus {
            dir: Path::new("C:/models").to_path_buf(),
            asr,
            vad,
            ct2,
            missing: Vec::new(),
        }
    }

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
    fn required_models_always_need_asr_and_vad() {
        assert!(required_models_error(&model_status(false, false, true), true).is_some());
        assert!(required_models_error(&model_status(true, false, true), true).is_some());
        assert!(required_models_error(&model_status(false, true, true), true).is_some());
        assert!(required_models_error(&model_status(true, true, true), true).is_none());
    }

    #[test]
    fn translation_model_is_optional_when_translation_is_off() {
        let status = model_status(true, true, false);
        assert!(required_models_error(&status, false).is_none());
        let error =
            required_models_error(&status, true).expect("the translation model is required");
        assert!(error.contains(models::CT2_MODEL_DIR), "{error}");
        assert!(error.contains("scripts/prepare-models.ps1"), "{error}");
    }

    #[test]
    fn missing_model_error_names_every_missing_model() {
        let error = required_models_error(&model_status(false, false, false), true).unwrap();
        assert!(error.contains(models::ASR_MODEL_FILE), "{error}");
        assert!(error.contains(models::VAD_MODEL_FILE), "{error}");
        assert!(error.contains(models::CT2_MODEL_DIR), "{error}");
        assert!(error.contains("scripts/prepare-models.ps1"), "{error}");
    }

    #[test]
    fn app_status_serializes_capture_and_models() {
        let status = AppStatus {
            capture: CaptureStatus::running(source()),
            models: ModelStatus {
                dir: Path::new("C:/models").to_path_buf(),
                asr: true,
                vad: false,
                ct2: true,
                missing: vec!["silero_vad.onnx".into()],
            },
        };
        let json = serde_json::to_value(&status).unwrap();
        assert_eq!(json["capture"]["state"], "running");
        assert_eq!(json["capture"]["source"]["process_name"], "Discord.exe");
        assert_eq!(json["models"]["dir"], "C:/models");
        assert_eq!(json["models"]["asr"], serde_json::json!(true));
        assert_eq!(json["models"]["vad"], serde_json::json!(false));
        assert_eq!(json["models"]["missing"][0], "silero_vad.onnx");
    }

    #[test]
    fn try_lock_capture_reports_a_busy_lock_without_blocking() {
        let held = CAPTURE_LOCK.lock().unwrap();
        assert!(matches!(try_lock_capture(), Ok(None)));
        drop(held);

        let available = try_lock_capture().expect("capture lock should not be poisoned");
        assert!(available.is_some());
    }
}

//! Model locations and presence checks.
//!
//! Models live in `%APPDATA%\com.translationchip.desktop\models` by default.
//! `TRANSLATIONCHIP_MODELS_DIR` overrides that directory.

use std::path::{Path, PathBuf};

use serde::Serialize;

pub const APP_IDENTIFIER: &str = "com.translationchip.desktop";
pub const MODELS_DIR_ENV: &str = "TRANSLATIONCHIP_MODELS_DIR";

/// TinyASR transcription model.
pub const ASR_MODEL_FILE: &str = "en-ru-uk.tzf";
/// Silero VAD model used by TinyASR.
pub const VAD_MODEL_FILE: &str = "silero_vad.onnx";
/// Directory with the converted CTranslate2 OPUS-MT model.
pub const CT2_MODEL_DIR: &str = "opus-mt-en-ru-ct2";
/// Files that must exist inside [`CT2_MODEL_DIR`].
pub const CT2_MODEL_FILES: [&str; 4] = ["model.bin", "config.json", "source.spm", "target.spm"];

/// Absolute paths of the individual models.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelPaths {
    pub asr: PathBuf,
    pub vad: PathBuf,
    pub ct2: PathBuf,
}

/// Result of checking a models directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelStatus {
    /// The models directory that was checked.
    pub dir: PathBuf,
    pub asr: bool,
    pub vad: bool,
    pub ct2: bool,
    /// Names of the missing models (files or the `opus-mt-en-ru-ct2` directory).
    pub missing: Vec<String>,
}

/// Returns `%APPDATA%\com.translationchip.desktop`.
pub fn default_app_data_dir() -> PathBuf {
    match std::env::var_os("APPDATA") {
        Some(appdata) if !appdata.is_empty() => PathBuf::from(appdata).join(APP_IDENTIFIER),
        _ => PathBuf::from(APP_IDENTIFIER),
    }
}

/// Resolves the models directory for an application data directory.
///
/// `TRANSLATIONCHIP_MODELS_DIR`, when set and non-empty, is used verbatim;
/// otherwise this is `<app_data_dir>/models`.
pub fn resolve_models_dir(app_data_dir: &Path) -> PathBuf {
    resolve_models_dir_with(
        app_data_dir,
        std::env::var_os(MODELS_DIR_ENV).map(PathBuf::from),
    )
}

fn resolve_models_dir_with(app_data_dir: &Path, override_dir: Option<PathBuf>) -> PathBuf {
    match override_dir {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => app_data_dir.join("models"),
    }
}

/// Returns the model paths below `dir`.
pub fn paths(dir: &Path) -> ModelPaths {
    ModelPaths {
        asr: dir.join(ASR_MODEL_FILE),
        vad: dir.join(VAD_MODEL_FILE),
        ct2: dir.join(CT2_MODEL_DIR),
    }
}

/// Checks which models are present below `dir`.
pub fn check(dir: &Path) -> ModelStatus {
    let model_paths = paths(dir);
    let asr = model_paths.asr.is_file();
    let vad = model_paths.vad.is_file();
    let ct2 = CT2_MODEL_FILES
        .iter()
        .all(|file| model_paths.ct2.join(file).is_file());

    let mut missing = Vec::new();
    if !asr {
        missing.push(ASR_MODEL_FILE.to_string());
    }
    if !vad {
        missing.push(VAD_MODEL_FILE.to_string());
    }
    if !ct2 {
        missing.push(CT2_MODEL_DIR.to_string());
    }

    ModelStatus {
        dir: dir.to_path_buf(),
        asr,
        vad,
        ct2,
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_models_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tc-models-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn check_reports_missing_files() {
        let dir = std::env::temp_dir().join(format!("tc-models-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = check(&dir);
        assert!(!s.asr && !s.vad && !s.ct2);
        assert_eq!(s.missing.len(), 3);
        std::fs::write(dir.join("en-ru-uk.tzf"), b"x").unwrap();
        assert!(check(&dir).asr);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn paths_use_expected_layout() {
        let dir = Path::new("C:/models");
        let p = paths(dir);
        assert_eq!(p.asr, dir.join("en-ru-uk.tzf"));
        assert_eq!(p.vad, dir.join("silero_vad.onnx"));
        assert_eq!(p.ct2, dir.join("opus-mt-en-ru-ct2"));
    }

    #[test]
    fn ct2_requires_all_model_files() {
        let dir = temp_models_dir("ct2");
        let status = check(&dir);
        assert!(!status.ct2);
        assert_eq!(
            status.missing,
            vec!["en-ru-uk.tzf", "silero_vad.onnx", "opus-mt-en-ru-ct2"]
        );

        let ct2 = paths(&dir).ct2;
        std::fs::create_dir_all(&ct2).unwrap();
        std::fs::write(ct2.join("model.bin"), b"x").unwrap();
        assert!(!check(&dir).ct2, "only model.bin is not a complete model");

        std::fs::write(ct2.join("config.json"), b"{}").unwrap();
        std::fs::write(ct2.join("source.spm"), b"x").unwrap();
        std::fs::write(ct2.join("target.spm"), b"x").unwrap();
        let status = check(&dir);
        assert!(status.ct2);
        assert_eq!(status.missing, vec!["en-ru-uk.tzf", "silero_vad.onnx"]);

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn status_lists_all_missing_models() {
        let dir = temp_models_dir("missing");
        let status = check(&dir);
        assert_eq!(status.dir, dir);
        assert_eq!(
            status.missing,
            vec!["en-ru-uk.tzf", "silero_vad.onnx", "opus-mt-en-ru-ct2"]
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn models_dir_defaults_to_subdirectory() {
        let app_data = Path::new("C:/app-data/com.translationchip.desktop");
        assert_eq!(
            resolve_models_dir_with(app_data, None),
            app_data.join("models")
        );
        assert_eq!(
            resolve_models_dir_with(app_data, Some(PathBuf::new())),
            app_data.join("models")
        );
    }

    #[test]
    fn models_dir_can_be_overridden() {
        let app_data = Path::new("C:/app-data/com.translationchip.desktop");
        let override_dir = PathBuf::from("D:/translation-models");
        assert_eq!(
            resolve_models_dir_with(app_data, Some(override_dir.clone())),
            override_dir
        );
    }
}

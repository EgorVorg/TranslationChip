//! English-to-Russian translation via CTranslate2 and SentencePiece.

pub mod ffi;
pub mod worker;

use std::path::Path;

pub use worker::{
    TranslateJob, TranslationHandle, TranslationResult, spawn_translation_worker,
    spawn_translation_worker_with,
};

/// A synchronous text translator.
///
/// The worker runs implementations of this trait on its own thread. Any error
/// is returned to the caller and leaves the application running.
pub trait Translator {
    fn translate(&self, text: &str) -> Result<String, String>;
}

/// OPUS-MT translation through the native CTranslate2 shim.
pub struct Ct2Translator {
    shim: ffi::Shim,
}

impl Ct2Translator {
    /// Loads `model.bin`, `config.json`, `source.spm` and `target.spm` from
    /// `model_dir`.
    pub fn new(model_dir: &Path, threads: usize) -> Result<Self, String> {
        Ok(Self {
            shim: ffi::Shim::new(model_dir, threads)?,
        })
    }

    /// Translates one sentence.
    pub fn translate(&self, text: &str) -> Result<String, String> {
        self.shim.translate(text)
    }
}

impl Translator for Ct2Translator {
    fn translate(&self, text: &str) -> Result<String, String> {
        Ct2Translator::translate(self, text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn translates_hello_when_model_present() {
        let dir = crate::models::paths(&crate::models::resolve_models_dir(
            &crate::models::default_app_data_dir(),
        ))
        .ct2;
        let t = Ct2Translator::new(&dir, 2).unwrap();
        let out = t.translate("Hello, how are you?").unwrap();
        assert!(
            out.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
            "got {out}"
        );
    }

    #[test]
    #[ignore]
    fn translates_from_non_ascii_model_path() {
        let source = crate::models::paths(&crate::models::resolve_models_dir(
            &crate::models::default_app_data_dir(),
        ))
        .ct2;
        let root =
            std::env::temp_dir().join(format!("tc-non-ascii-models-{}-модели", std::process::id()));
        let target = root.join("opus-mt-en-ru-ct2");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&target).unwrap();
        for entry in std::fs::read_dir(&source).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_file() {
                std::fs::copy(entry.path(), target.join(entry.file_name())).unwrap();
            }
        }

        let out = {
            let translator = Ct2Translator::new(&target, 2).unwrap();
            translator.translate("Hello, how are you?").unwrap()
        };
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            out.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c)),
            "got {out}"
        );
    }

    #[test]
    fn missing_model_is_reported_as_error() {
        let dir = std::env::temp_dir().join(format!("tc-missing-model-{}", std::process::id()));
        let error = match Ct2Translator::new(&dir, 1) {
            Ok(_) => panic!("loading a missing model must fail"),
            Err(error) => error,
        };
        assert!(
            error.contains("source.spm"),
            "unexpected error message: {error}"
        );
    }
}

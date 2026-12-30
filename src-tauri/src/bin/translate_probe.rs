//! Translates one sentence with the prepared OPUS-MT model.
//!
//! Usage: cargo run --bin translate_probe -- "Hello, how are you?"

use std::process::ExitCode;

use translation_chip_lib::models;
use translation_chip_lib::translate::Ct2Translator;

fn main() -> ExitCode {
    let Some(text) = std::env::args().nth(1) else {
        eprintln!("usage: translate_probe <text>");
        return ExitCode::from(2);
    };

    let models_dir = models::resolve_models_dir(&models::default_app_data_dir());
    let model_dir = models::paths(&models_dir).ct2;

    match Ct2Translator::new(&model_dir, 2).and_then(|translator| translator.translate(&text)) {
        Ok(translated) => {
            println!("{translated}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("translate_probe: {error}");
            ExitCode::from(1)
        }
    }
}

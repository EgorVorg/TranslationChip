//! Headless TinyASR probe.
//!
//! Usage:
//!   asr_probe --wav <file.wav>
//!   asr_probe <file.wav>
//!
//! The WAV is converted to 16 kHz mono, fed to TinyASR in 20 ms chunks and
//! every event is printed to stdout. Model failures go to stderr and exit 1.

use std::path::PathBuf;
use std::process::ExitCode;

use tinyasr::{Event, Options, Session};
use translation_chip_lib::asr::{CHUNK_SAMPLES, join_words, read_wav};
use translation_chip_lib::models;

fn usage() -> &'static str {
    "Usage: asr_probe --wav <file.wav> | asr_probe <file.wav>\n\nFeeds a 16-bit PCM WAV to TinyASR in 20 ms chunks and prints every event.\n"
}

fn parse_args() -> Result<PathBuf, String> {
    let mut wav: Option<PathBuf> = None;
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--wav" => {
                let path = iter
                    .next()
                    .ok_or_else(|| "--wav requires a path".to_owned())?;
                if wav.is_some() {
                    return Err("more than one WAV path given".to_owned());
                }
                wav = Some(PathBuf::from(path));
            }
            "-h" | "--help" => {
                print!("{}", usage());
                std::process::exit(0);
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown argument: {other}"));
            }
            other => {
                if wav.is_some() {
                    return Err("more than one WAV path given".to_owned());
                }
                wav = Some(PathBuf::from(other));
            }
        }
    }
    wav.ok_or_else(|| "missing WAV path".to_owned())
}

fn print_event(event: &Event, committed: &mut Vec<String>) {
    match event {
        Event::Partial { open, tail } => {
            let mut words = open.clone();
            words.extend(tail.iter().cloned());
            println!("partial: {}", join_words(&words));
        }
        Event::Commit(words) => {
            let text = join_words(words);
            println!("commit: {text}");
            if !text.is_empty() {
                committed.push(text);
            }
        }
        Event::Replace(words) => println!("replace: {}", join_words(words)),
        Event::Eou { at, p } => println!("eou: at={at:.2}s p={p:.3}"),
    }
}

fn main() -> ExitCode {
    let path = match parse_args() {
        Ok(path) => path,
        Err(error) => {
            eprintln!("asr_probe: {error}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };

    let models_dir = models::resolve_models_dir(&models::default_app_data_dir());
    let paths = models::paths(&models_dir);
    let mut models = match tinyasr::Models::load_file(&paths.asr, &paths.vad) {
        Ok(models) => models,
        Err(error) => {
            eprintln!(
                "asr_probe: failed to load models from {}: {error}",
                models_dir.display()
            );
            return ExitCode::from(1);
        }
    };
    models.set_threads(2);

    let mut session = match Session::new(
        &models,
        "en",
        Options {
            beam: 4,
            ..Options::default()
        },
    ) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("asr_probe: {error}");
            return ExitCode::from(1);
        }
    };

    let samples = match read_wav(&path) {
        Ok(samples) => samples,
        Err(error) => {
            eprintln!("asr_probe: {error}");
            return ExitCode::from(1);
        }
    };
    println!(
        "input: {} samples ({:.3} s at 16 kHz)",
        samples.len(),
        samples.len() as f64 / 16_000.0
    );

    let mut committed = Vec::new();
    for chunk in samples.chunks(CHUNK_SAMPLES) {
        for event in session.push(chunk) {
            print_event(&event, &mut committed);
        }
    }
    for event in session.finish() {
        print_event(&event, &mut committed);
    }
    println!("committed: {}", committed.join(" "));
    ExitCode::SUCCESS
}

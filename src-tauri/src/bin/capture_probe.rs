//! Headless process-loopback capture probe.
//!
//! Usage:
//!   capture_probe --list
//!   capture_probe --app <exe> [--seconds <n>] [--out <wav>]
//!   capture_probe --pid <n> [--seconds <n>] [--out <wav>]
//!
//! The output is a 16 kHz mono 16-bit WAV file. Status transitions and the
//! final RMS/peak levels are printed to stdout; errors go to stderr and the
//! process exits non-zero.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::{RecvTimeoutError, bounded};
use translation_chip_lib::audio::{self, AudioSource};
use translation_chip_lib::state::{CaptureState, CaptureStatus};

const SAMPLE_RATE: u32 = 16_000;

struct Args {
    list: bool,
    app: Option<String>,
    pid: Option<u32>,
    seconds: f64,
    out: PathBuf,
}

fn usage() -> &'static str {
    "Usage:\n  capture_probe --list\n  capture_probe --app <exe> [--seconds <n>] [--out <wav>]\n  capture_probe --pid <n> [--seconds <n>] [--out <wav>]\n\n--seconds defaults to 5; --out defaults to capture.wav (16 kHz mono 16-bit WAV).\n"
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        list: false,
        app: None,
        pid: None,
        seconds: 5.0,
        out: PathBuf::from("capture.wav"),
    };
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--list" => args.list = true,
            "--app" => {
                args.app = Some(iter.next().ok_or("--app requires an executable name")?);
            }
            "--pid" => {
                let value = iter.next().ok_or("--pid requires a value")?;
                args.pid = Some(
                    value
                        .parse()
                        .map_err(|_| format!("invalid --pid value: {value}"))?,
                );
            }
            "--seconds" => {
                let value = iter.next().ok_or("--seconds requires a value")?;
                args.seconds = value
                    .parse()
                    .map_err(|_| format!("invalid --seconds value: {value}"))?;
                if args.seconds <= 0.0 || !args.seconds.is_finite() {
                    return Err(format!("--seconds must be a positive number: {value}"));
                }
            }
            "--out" => {
                args.out = PathBuf::from(iter.next().ok_or("--out requires a path")?);
            }
            "-h" | "--help" => {
                print!("{}", usage());
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if args.app.is_some() && args.pid.is_some() {
        return Err("use either --app or --pid, not both".to_owned());
    }
    if !args.list && args.app.is_none() && args.pid.is_none() {
        return Err("specify --list, --app or --pid".to_owned());
    }
    Ok(args)
}

fn normalized_name(name: &str) -> String {
    let basename = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
    let lower = basename.to_ascii_lowercase();
    lower
        .strip_suffix(".exe")
        .map(str::to_owned)
        .unwrap_or(lower)
}

fn app_matches(process_name: &str, wanted: &str) -> bool {
    !process_name.trim().is_empty()
        && !wanted.trim().is_empty()
        && normalized_name(process_name) == normalized_name(wanted)
}

fn choose_source(args: &Args, sources: &[AudioSource]) -> Result<AudioSource, String> {
    if let Some(pid) = args.pid {
        if !audio::process_alive(pid) {
            return Err(format!("process {pid} is not running"));
        }
        // Using the "pid <n>" fallback name makes start_capture target this
        // exact PID without resolving by executable name.
        let process_name = format!("pid {pid}");
        if let Some(session) = sources.iter().find(|source| source.pid == pid) {
            return Ok(AudioSource {
                process_name: process_name.clone(),
                display_name: process_name,
                ..session.clone()
            });
        }
        let template = sources
            .first()
            .ok_or("no active audio endpoint found; start any playback first")?;
        return Ok(AudioSource {
            endpoint_id: template.endpoint_id.clone(),
            endpoint_name: template.endpoint_name.clone(),
            process_name: process_name.clone(),
            pid,
            display_name: process_name,
        });
    }

    let app = args.app.as_deref().ok_or("specify --app or --pid")?;
    if let Some(session) = sources
        .iter()
        .find(|source| app_matches(&source.process_name, app))
    {
        return Ok(session.clone());
    }
    let template = sources
        .first()
        .ok_or_else(|| format!("no active audio session found for {app}"))?;
    Ok(AudioSource {
        endpoint_id: template.endpoint_id.clone(),
        endpoint_name: template.endpoint_name.clone(),
        process_name: app.rsplit(['\\', '/']).next().unwrap_or(app).to_owned(),
        pid: 0,
        display_name: app.to_owned(),
    })
}

fn print_sources() -> ExitCode {
    match audio::list_sources() {
        Ok(sources) if sources.is_empty() => {
            println!("no active audio sessions");
            ExitCode::SUCCESS
        }
        Ok(sources) => {
            for source in sources {
                println!(
                    "{} | {} | pid={} | {}",
                    source.endpoint_name, source.process_name, source.pid, source.display_name
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("capture_probe: {error}");
            ExitCode::from(1)
        }
    }
}

fn write_wav(path: &Path, samples: &[f32]) -> Result<(), String> {
    let data_len =
        u32::try_from(samples.len() * 2).map_err(|_| "recording is too long".to_owned())?;
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);

    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36u32 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVE");
    bytes.extend_from_slice(b"fmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
    bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
    bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    bytes.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());

    for &sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }

    let mut file = File::create(path)
        .map_err(|error| format!("failed to create {}: {error}", path.display()))?;
    file.write_all(&bytes)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    file.flush()
        .map_err(|error| format!("failed to flush {}: {error}", path.display()))
}

fn rms(samples: &[f32]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples
        .iter()
        .map(|&sample| {
            let sample = f64::from(sample);
            sample * sample
        })
        .sum();
    (sum / samples.len() as f64).sqrt()
}

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .map(|sample| sample.abs())
        .fold(0.0f32, f32::max)
}

fn run_capture(source: AudioSource, seconds: f64, out: &Path) -> ExitCode {
    let (tx, rx) = bounded::<Vec<f32>>(16);
    let status = Arc::new(Mutex::new(None::<CaptureStatus>));
    let callback_status = Arc::clone(&status);
    let on_status: Box<dyn Fn(CaptureStatus) + Send + Sync> = Box::new(move |new_status| {
        match &new_status {
            CaptureStatus {
                state: CaptureState::Running,
                source: Some(source),
                ..
            } => println!(
                "status: running for {} (pid {})",
                source.process_name, source.pid
            ),
            CaptureStatus {
                state: CaptureState::Error,
                message,
                ..
            } => eprintln!(
                "status: error: {}",
                message.as_deref().unwrap_or("unknown error")
            ),
            other => println!("status: {:?}", other.state),
        }
        *callback_status
            .lock()
            .expect("capture status mutex poisoned") = Some(new_status);
    });

    let handle = match audio::start_capture(&source, tx, on_status) {
        Ok(handle) => handle,
        Err(error) => {
            eprintln!("capture_probe: {error}");
            return ExitCode::from(2);
        }
    };

    let deadline = Instant::now() + Duration::from_secs_f64(seconds);
    let mut samples = Vec::new();
    let mut failed = false;
    loop {
        let current = status
            .lock()
            .expect("capture status mutex poisoned")
            .clone();
        if matches!(
            current,
            Some(CaptureStatus {
                state: CaptureState::Error,
                ..
            })
        ) {
            failed = true;
            break;
        }

        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let wait = (deadline - now).min(Duration::from_millis(50));
        match rx.recv_timeout(wait) {
            Ok(chunk) => samples.extend(chunk),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }

    handle.stop();
    for chunk in rx.try_iter() {
        samples.extend(chunk);
    }

    let current = status
        .lock()
        .expect("capture status mutex poisoned")
        .clone();
    if matches!(
        current,
        Some(CaptureStatus {
            state: CaptureState::Error,
            ..
        })
    ) {
        failed = true;
    }

    let level = rms(&samples);
    println!(
        "captured {} samples ({:.3} s), rms={level:.6}, peak={:.6}",
        samples.len(),
        samples.len() as f64 / f64::from(SAMPLE_RATE),
        peak(&samples)
    );
    if let Err(error) = write_wav(out, &samples) {
        eprintln!("capture_probe: {error}");
        return ExitCode::from(1);
    }
    println!("wrote {}", out.display());

    if failed {
        eprintln!("capture_probe: capture ended with an error");
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("capture_probe: {error}\n\n{}", usage());
            return ExitCode::from(2);
        }
    };
    if args.list {
        return print_sources();
    }

    let sources = match audio::list_sources() {
        Ok(sources) => sources,
        Err(error) => {
            eprintln!("capture_probe: {error}");
            return ExitCode::from(1);
        }
    };
    let source = match choose_source(&args, &sources) {
        Ok(source) => source,
        Err(error) => {
            eprintln!("capture_probe: {error}");
            return ExitCode::from(2);
        }
    };

    run_capture(source, args.seconds, &args.out)
}

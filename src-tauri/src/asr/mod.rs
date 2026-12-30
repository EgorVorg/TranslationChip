//! Speech recognition: TinyASR worker, WAV loading and the subtitle event
//! bridge.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;

use crossbeam_channel::{Receiver, Sender, bounded, select, unbounded};
use tinyasr::{Event, Models, Options, Session};

use crate::audio::{Resampler, downmix};
use crate::state::{CaptureStatus, StatusInner};
use crate::subtitle::SubtitleMsg;

/// Sample rate TinyASR expects.
const SAMPLE_RATE: u32 = 16_000;
/// Audio chunk size used by the probe and tests (20 ms at 16 kHz).
pub const CHUNK_SAMPLES: usize = 320;
/// Capacity of the audio channel between capture and the worker.
const AUDIO_CHANNEL_CAPACITY: usize = 16;

/// Joins recognized words into one line.
///
/// Words are separated by a space unless `Word::join` marks them as attached
/// to the previous word (for example punctuation in Khmers). An empty slice
/// yields an empty string.
pub fn join_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for word in words {
        if word.text.is_empty() {
            continue;
        }
        if !out.is_empty() && !word.join {
            out.push(' ');
        }
        out.push_str(&word.text);
    }
    out
}

/// Reads a 16-bit PCM WAV file and returns 16 kHz mono samples in [-1, 1].
pub fn read_wav(path: &Path) -> Result<Vec<f32>, String> {
    let bytes = std::fs::read(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    decode_wav(&bytes)
}

/// Decodes a 16-bit PCM RIFF/WAVE file, downmixing to mono and resampling to
/// 16 kHz.
fn decode_wav(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".to_owned());
    }
    // (format tag, channels, sample rate, bits per sample)
    let mut format: Option<(u16, u16, u32, u16)> = None;
    let mut samples: Option<Vec<f32>> = None;
    let mut offset = 12usize;
    while offset + 8 <= bytes.len() {
        let id = &bytes[offset..offset + 4];
        let size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .expect("chunk size is four bytes"),
        ) as usize;
        let body = offset + 8;
        let end = body
            .checked_add(size)
            .filter(|end| *end <= bytes.len())
            .ok_or_else(|| "truncated WAV chunk".to_owned())?;

        if id == b"fmt " {
            if size < 16 {
                return Err("WAV fmt chunk is too short".to_owned());
            }
            let tag = u16::from_le_bytes([bytes[body], bytes[body + 1]]);
            let channels = u16::from_le_bytes([bytes[body + 2], bytes[body + 3]]);
            let rate = u32::from_le_bytes(
                bytes[body + 4..body + 8]
                    .try_into()
                    .expect("sample rate is four bytes"),
            );
            let bits = u16::from_le_bytes([bytes[body + 14], bytes[body + 15]]);
            format = Some((tag, channels, rate, bits));
        } else if id == b"data" {
            let (tag, channels, rate, bits) =
                format.ok_or_else(|| "WAV data chunk appears before fmt".to_owned())?;
            if tag != 1 {
                return Err(format!(
                    "unsupported WAV format tag {tag}; only 16-bit PCM is supported"
                ));
            }
            if bits != 16 {
                return Err(format!(
                    "unsupported WAV sample width {bits}; only 16-bit PCM is supported"
                ));
            }
            if channels == 0 {
                return Err("WAV has zero channels".to_owned());
            }
            // `chunks_exact` is avoided because clippy suggests `as_chunks`,
            // which is newer than the Rust 1.85 compatibility floor.
            let mut frames = Vec::with_capacity((end - body) / 2);
            let mut at = body;
            while at + 2 <= end {
                let sample = i16::from_le_bytes([bytes[at], bytes[at + 1]]);
                frames.push(f32::from(sample) / 32_768.0);
                at += 2;
            }
            let mono = downmix(&frames, channels);
            let mono = if rate == SAMPLE_RATE || rate == 0 {
                mono
            } else {
                Resampler::new(rate, SAMPLE_RATE).process(&mono)
            };
            samples = Some(mono);
        }
        // Chunks are word-aligned.
        offset = end + (size & 1);
    }
    samples.ok_or_else(|| "WAV has no data chunk".to_owned())
}

/// Runtime configuration for one recognition session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AsrConfig {
    pub low_cpu: bool,
    pub threads: usize,
    pub beam: usize,
}

/// Configuration, subtitle sink and readiness channel for a Start/restart.
type StartRequest = (AsrConfig, Sender<SubtitleMsg>, Sender<Result<(), String>>);

enum WorkerCommand {
    Start {
        config: AsrConfig,
        subtitle: Sender<SubtitleMsg>,
        /// Delivered once models and the new session are ready, or with the
        /// load/session failure. The caller waits on this before starting
        /// capture so a corrupted model fails the Start command instead of
        /// leaving a capture thread running without subtitles.
        ready: Sender<Result<(), String>>,
    },
    /// Ends the current session. `ack` is signalled only after the session has
    /// been finished and every event of that finish has been forwarded.
    Stop {
        ack: Sender<()>,
    },
    Shutdown,
}

enum SessionEnd {
    Stopped,
    Shutdown,
    Restart {
        config: AsrConfig,
        subtitle: Sender<SubtitleMsg>,
        ready: Sender<Result<(), String>>,
    },
}

/// Handle to the TinyASR worker thread.
pub struct AsrWorker {
    commands: Sender<WorkerCommand>,
    audio: Sender<Vec<f32>>,
}

impl AsrWorker {
    /// Starts (or restarts) a recognition session for the audio arriving on
    /// [`AsrWorker::audio_tx`] and waits until the worker has loaded the models
    /// and created the session. Events are forwarded to `subtitle`.
    ///
    /// Returns the worker's model or session error so the caller can fail the
    /// Start command before starting capture. Returns an error if the worker
    /// thread has stopped.
    pub fn start(&self, config: AsrConfig, subtitle: Sender<SubtitleMsg>) -> Result<(), String> {
        let (ready_tx, ready_rx) = bounded::<Result<(), String>>(1);
        if self
            .commands
            .send(WorkerCommand::Start {
                config,
                subtitle,
                ready: ready_tx,
            })
            .is_err()
        {
            return Err("ASR worker has stopped".to_owned());
        }
        match ready_rx.recv() {
            Ok(result) => result,
            Err(_) => Err("ASR worker stopped before the session was ready".to_owned()),
        }
    }

    /// Ends the current session and waits until it has been drained.
    ///
    /// The call returns only after the worker has committed the remaining
    /// queued audio, run the session's `finish()` and forwarded every final
    /// event to the subtitle channel. Senders that run after this method
    /// returns (for example a subsequent `subtitle.reset()`) are therefore
    /// queued behind all events of the old session.
    ///
    /// The worker acknowledges immediately when it is idle. If the worker
    /// thread has already exited, the acknowledgement never arrives and the
    /// wait is skipped.
    pub fn stop(&self) {
        let (ack_tx, ack_rx) = bounded::<()>(1);
        if self
            .commands
            .send(WorkerCommand::Stop { ack: ack_tx })
            .is_err()
        {
            return;
        }
        let _ = ack_rx.recv();
    }

    /// A bounded sender that capture threads use to deliver audio chunks.
    pub fn audio_tx(&self) -> Sender<Vec<f32>> {
        self.audio.clone()
    }
}

impl Drop for AsrWorker {
    fn drop(&mut self) {
        let _ = self.commands.send(WorkerCommand::Shutdown);
    }
}

/// Spawns the TinyASR worker; model and session failures are reported through
/// the shared capture status.
pub fn spawn_asr_worker(models_dir: PathBuf, status: Arc<StatusInner>) -> AsrWorker {
    spawn_asr_worker_with(
        models_dir,
        Box::new(move |message| {
            status.set(CaptureStatus::error(message));
        }),
    )
}

/// Spawns the TinyASR worker with a custom failure sink (used by tests).
pub fn spawn_asr_worker_with(
    models_dir: PathBuf,
    on_error: Box<dyn Fn(String) + Send>,
) -> AsrWorker {
    let (commands, command_rx) = unbounded::<WorkerCommand>();
    let (audio, audio_rx) = bounded::<Vec<f32>>(AUDIO_CHANNEL_CAPACITY);
    let spawned = thread::Builder::new()
        .name("tinyasr-worker".to_string())
        .spawn(move || run_worker(models_dir, on_error, command_rx, audio_rx));
    if let Err(error) = spawned {
        panic!("failed to spawn TinyASR worker thread: {error}");
    }
    AsrWorker { commands, audio }
}

fn run_worker(
    models_dir: PathBuf,
    on_error: Box<dyn Fn(String) + Send>,
    commands: Receiver<WorkerCommand>,
    audio: Receiver<Vec<f32>>,
) {
    let mut models: Option<Box<Models>> = None;
    let mut restart: Option<StartRequest> = None;

    loop {
        let (config, subtitle, ready) = match restart.take() {
            Some(pair) => pair,
            None => match wait_for_start(&commands, &audio) {
                Some(pair) => pair,
                None => return,
            },
        };

        if models.is_none() {
            let paths = crate::models::paths(&models_dir);
            match Models::load_file(&paths.asr, &paths.vad) {
                Ok(loaded) => models = Some(Box::new(loaded)),
                Err(error) => {
                    let message = format!("ASR model load failed: {error}");
                    on_error(message.clone());
                    let _ = ready.send(Err(message));
                    continue;
                }
            }
        }

        let loaded = models.as_mut().expect("models are loaded");
        loaded.set_threads(config.threads.max(1));
        let options = Options {
            low_cpu: config.low_cpu,
            beam: config.beam.max(1),
            ..Options::default()
        };
        let session = match Session::new(loaded, "en", options) {
            Ok(session) => session,
            Err(error) => {
                let message = format!("ASR session failed: {error}");
                on_error(message.clone());
                let _ = ready.send(Err(message));
                continue;
            }
        };
        // The session exists now; the caller may start capture.
        let _ = ready.send(Ok(()));
        let ended = run_session(session, &audio, &commands, &subtitle);

        match ended {
            SessionEnd::Stopped => {}
            SessionEnd::Shutdown => return,
            SessionEnd::Restart {
                config,
                subtitle,
                ready,
            } => {
                restart = Some((config, subtitle, ready));
            }
        }
    }
}

/// Waits for a Start command, discarding audio while no session is active.
fn wait_for_start(
    commands: &Receiver<WorkerCommand>,
    audio: &Receiver<Vec<f32>>,
) -> Option<StartRequest> {
    loop {
        select! {
            recv(commands) -> command => match command {
                Ok(WorkerCommand::Start {
                    config,
                    subtitle,
                    ready,
                }) => {
                    return Some((config, subtitle, ready));
                }
                Ok(WorkerCommand::Stop { ack }) => {
                    // No session is running, so there is nothing to drain.
                    let _ = ack.send(());
                }
                Ok(WorkerCommand::Shutdown) | Err(_) => return None,
            },
            recv(audio) -> chunk => {
                // A disconnected audio channel means the handle was dropped.
                if chunk.is_err() {
                    return None;
                }
            }
        }
    }
}

fn run_session(
    mut session: Session<'_>,
    audio: &Receiver<Vec<f32>>,
    commands: &Receiver<WorkerCommand>,
    subtitle: &Sender<SubtitleMsg>,
) -> SessionEnd {
    loop {
        select! {
            recv(audio) -> chunk => match chunk {
                Ok(chunk) => forward(subtitle, session.push(&chunk)),
                Err(_) => {
                    finish_session(&mut session, audio, subtitle);
                    return SessionEnd::Stopped;
                }
            },
            recv(commands) -> command => match command {
                Ok(WorkerCommand::Stop { ack }) => {
                    finish_session(&mut session, audio, subtitle);
                    // Acknowledge only after finish_session forwarded every
                    // final event, so `AsrWorker::stop` is a drain barrier.
                    let _ = ack.send(());
                    return SessionEnd::Stopped;
                }
                Ok(WorkerCommand::Shutdown) => {
                    finish_session(&mut session, audio, subtitle);
                    return SessionEnd::Shutdown;
                }
                Ok(WorkerCommand::Start {
                    config,
                    subtitle: next,
                    ready,
                }) => {
                    finish_session(&mut session, audio, subtitle);
                    return SessionEnd::Restart {
                        config,
                        subtitle: next,
                        ready,
                    };
                }
                Err(_) => {
                    finish_session(&mut session, audio, subtitle);
                    return SessionEnd::Shutdown;
                }
            }
        }
    }
}

/// Pushes every audio chunk already accepted by the active session, in order,
/// and only then finishes it.
///
/// A command can win the `select!` while up to the channel capacity (16 chunks,
/// ~320 ms) of captured audio is still queued. That buffered tail is where the
/// last word of an utterance lives, so it must not be dropped before `finish`.
fn finish_session(
    session: &mut Session<'_>,
    audio: &Receiver<Vec<f32>>,
    subtitle: &Sender<SubtitleMsg>,
) {
    for chunk in audio.try_iter() {
        forward(subtitle, session.push(&chunk));
    }
    forward(subtitle, session.finish());
}

fn forward(subtitle: &Sender<SubtitleMsg>, events: Vec<Event>) {
    for event in events {
        let _ = subtitle.send(SubtitleMsg::Asr(event));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subtitle::SubtitleMsg;
    use crossbeam_channel::{RecvTimeoutError, unbounded};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};
    use tinyasr::Event;

    fn w(text: &str) -> tinyasr::Word {
        tinyasr::Word {
            text: text.into(),
            start: 0.0,
            end: 0.0,
            join: false,
        }
    }

    fn joined(text: &str) -> tinyasr::Word {
        tinyasr::Word {
            join: true,
            ..w(text)
        }
    }

    #[test]
    fn joins_with_space_unless_join_flag() {
        assert_eq!(
            join_words(&[w("Hello,"), w("world"), joined("!")]),
            "Hello, world!"
        );
        assert_eq!(join_words(&[]), "");
    }

    /// Encodes PCM16 samples into a minimal RIFF/WAVE file.
    fn pcm_wav(rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn read_wav_decodes_pcm16_mono() {
        let bytes = pcm_wav(16_000, 1, &[0, 16_384, -16_384]);
        assert_eq!(decode_wav(&bytes).unwrap(), vec![0.0, 0.5, -0.5]);
    }

    #[test]
    fn read_wav_downmixes_stereo_and_resamples() {
        let rate = 48_000u32;
        let frames = rate as usize;
        let mut samples = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let value = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / rate as f32).sin() * 0.5;
            let sample = (value * 32_767.0).round() as i16;
            samples.push(sample);
            samples.push(sample);
        }
        let out = decode_wav(&pcm_wav(rate, 2, &samples)).unwrap();
        assert!(
            (out.len() as i32 - 16_000).abs() <= 128,
            "unexpected output length: {}",
            out.len()
        );
        let middle = &out[1000..out.len() - 1000];
        let rms = (middle.iter().map(|x| x * x).sum::<f32>() / middle.len() as f32).sqrt();
        assert!(rms > 0.25 && rms < 0.45, "1 kHz passband rms={rms}");
    }

    #[test]
    fn read_wav_rejects_non_wav_data() {
        assert!(decode_wav(b"not a RIFF/WAVE file").is_err());
    }

    #[test]
    fn missing_models_are_reported_as_errors() {
        let dir = std::env::temp_dir().join(format!("tc-asr-missing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (errors_tx, errors_rx) = unbounded::<String>();
        let (sub_tx, _sub_rx) = unbounded::<SubtitleMsg>();
        let worker = spawn_asr_worker_with(
            dir.clone(),
            Box::new(move |message| {
                let _ = errors_tx.send(message);
            }),
        );
        let result = worker.start(
            AsrConfig {
                low_cpu: true,
                threads: 1,
                beam: 1,
            },
            sub_tx,
        );
        let ready_error = result.expect_err("start must fail before the caller starts capture");
        assert!(
            ready_error.contains("ASR"),
            "unexpected readiness error: {ready_error}"
        );
        let message = errors_rx
            .recv_timeout(Duration::from_secs(10))
            .expect("the worker must report a model load failure");
        assert!(
            message.contains("ASR"),
            "unexpected error message: {message}"
        );
    }

    fn models_dir() -> PathBuf {
        crate::models::resolve_models_dir(&crate::models::default_app_data_dir())
    }

    fn fixture_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/hello.wav")
    }

    fn load_models() -> tinyasr::Models {
        let dir = models_dir();
        let paths = crate::models::paths(&dir);
        tinyasr::Models::load_file(&paths.asr, &paths.vad).unwrap_or_else(|error| {
            panic!(
                "failed to load TinyASR models from {}: {error}; set TRANSLATIONCHIP_MODELS_DIR",
                dir.display()
            )
        })
    }

    #[test]
    #[ignore]
    fn silence_produces_no_commits() {
        let models = load_models();
        let mut session =
            tinyasr::Session::new(&models, "en", tinyasr::Options::default()).unwrap();
        let mut events = Vec::new();
        for _ in 0..5 {
            events.extend(session.push(&vec![0.0f32; 16_000]));
        }
        events.extend(session.finish());
        assert!(
            !events.iter().any(|event| matches!(event, Event::Commit(_))),
            "5 s of silence must not commit: {events:?}"
        );
    }

    #[test]
    #[ignore]
    fn hello_wav_commits() {
        let models = load_models();
        let mut session =
            tinyasr::Session::new(&models, "en", tinyasr::Options::default()).unwrap();
        let audio = read_wav(&fixture_path()).unwrap();
        let mut events = Vec::new();
        for chunk in audio.chunks(320) {
            events.extend(session.push(chunk));
        }
        events.extend(session.finish());
        let commits: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                Event::Commit(words) => Some(join_words(words)),
                _ => None,
            })
            .collect();
        assert!(
            commits
                .iter()
                .any(|text| text.to_lowercase().contains("hello")),
            "expected a commit containing 'hello', got {commits:?}"
        );
    }

    /// Audio for the queued-tail regression test: the first 900 ms of the
    /// fixture.
    ///
    /// On this prefix TinyASR still commits "Hello, how are you today?", but
    /// the final word is supported only by the last ~240 ms: with the trailing
    /// audio missing the same prefix commits without "today". So any queued
    /// tail chunk dropped at `Stop` makes the test fail.
    ///
    /// Trimming only the fixture's exact trailing silence is not enough: the
    /// model still recognizes "today?" when up to ~400 ms of the end is cut,
    /// so the buffered-tail race would stay invisible.
    fn hello_tail_critical() -> Vec<f32> {
        let mut samples = read_wav(&fixture_path()).unwrap();
        samples.truncate(14_400); // 0.9 s at 16 kHz
        samples
    }

    #[test]
    #[ignore]
    fn worker_drains_queued_tail_audio_on_stop() {
        let (errors_tx, errors_rx) = unbounded::<String>();
        let worker = spawn_asr_worker_with(
            models_dir(),
            Box::new(move |message| {
                let _ = errors_tx.send(message);
            }),
        );
        let (sub_tx, sub_rx) = unbounded::<SubtitleMsg>();
        worker
            .start(
                AsrConfig {
                    low_cpu: true,
                    threads: 2,
                    beam: 4,
                },
                sub_tx,
            )
            .expect("worker must be ready before capture starts");
        let audio = worker.audio_tx();
        let samples = hello_tail_critical();
        for chunk in samples.chunks(CHUNK_SAMPLES) {
            audio.send(chunk.to_vec()).unwrap();
        }
        // Stop is queued right behind the last audio chunk; if the worker
        // picks Stop while audio is still buffered, that tail must still be
        // pushed into the session before finish().
        worker.stop();

        let deadline = Instant::now() + Duration::from_secs(20);
        let mut commits = Vec::new();
        let mut seen_commit = false;
        while Instant::now() < deadline {
            let wait = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(250));
            match sub_rx.recv_timeout(wait) {
                Ok(SubtitleMsg::Asr(Event::Commit(words))) => {
                    commits.push(join_words(&words));
                    seen_commit = true;
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    if seen_commit {
                        break;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }

        let errors: Vec<String> = errors_rx.try_iter().collect();
        assert!(errors.is_empty(), "worker reported errors: {errors:?}");
        assert!(
            commits
                .iter()
                .any(|text| text.to_lowercase().contains("today")),
            "queued tail audio was dropped; commits={commits:?}"
        );
    }

    #[test]
    #[ignore]
    fn worker_commits_hello_wav() {
        let (errors_tx, errors_rx) = unbounded::<String>();
        let worker = spawn_asr_worker_with(
            models_dir(),
            Box::new(move |message| {
                let _ = errors_tx.send(message);
            }),
        );
        let (sub_tx, sub_rx) = unbounded::<SubtitleMsg>();
        worker
            .start(
                AsrConfig {
                    low_cpu: true,
                    threads: 2,
                    beam: 4,
                },
                sub_tx,
            )
            .expect("worker must be ready before capture starts");
        let audio = worker.audio_tx();
        let samples = read_wav(&fixture_path()).unwrap();
        for chunk in samples.chunks(320) {
            audio.send(chunk.to_vec()).unwrap();
        }
        worker.stop();

        let deadline = Instant::now() + Duration::from_secs(30);
        let mut commits = Vec::new();
        while Instant::now() < deadline {
            let wait = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(250));
            match sub_rx.recv_timeout(wait) {
                Ok(SubtitleMsg::Asr(Event::Commit(words))) => {
                    let text = join_words(&words);
                    if text.to_lowercase().contains("hello") {
                        commits.push(text);
                        break;
                    }
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        let errors: Vec<String> = errors_rx.try_iter().collect();
        assert!(errors.is_empty(), "worker reported errors: {errors:?}");
        assert!(!commits.is_empty(), "expected the worker to commit 'hello'");
    }

    #[test]
    #[ignore]
    fn stop_is_synchronous_and_events_precede_reset() {
        let (errors_tx, errors_rx) = unbounded::<String>();
        let worker = spawn_asr_worker_with(
            models_dir(),
            Box::new(move |message| {
                let _ = errors_tx.send(message);
            }),
        );
        let (sub_tx, sub_rx) = unbounded::<SubtitleMsg>();
        // A second sender on the same channel stands in for `subtitle.tx()`:
        // the start flow sends Reset there after `stop()` has returned.
        let reset_tx = sub_tx.clone();
        worker
            .start(
                AsrConfig {
                    low_cpu: true,
                    threads: 2,
                    beam: 4,
                },
                sub_tx,
            )
            .expect("worker must be ready before capture starts");
        let audio = worker.audio_tx();
        let samples = read_wav(&fixture_path()).unwrap();
        for chunk in samples.chunks(CHUNK_SAMPLES) {
            audio.send(chunk.to_vec()).unwrap();
        }

        // `stop()` may only return once the worker has drained queued audio,
        // finished the session and forwarded its final events.
        worker.stop();
        let drained: Vec<SubtitleMsg> = sub_rx.try_iter().collect();
        assert!(
            drained
                .iter()
                .any(|message| matches!(message, SubtitleMsg::Asr(Event::Commit(_)))),
            "stop() returned before the final Commit was forwarded: {drained:?}"
        );

        // Reset goes in only after stop() returned, so it is queued behind the
        // drained finals. The actor processes those finals first and then
        // clears them, instead of letting them surface after the reset.
        reset_tx.send(SubtitleMsg::Reset).unwrap();
        let after_reset: Vec<SubtitleMsg> = sub_rx.try_iter().collect();
        assert_eq!(after_reset, vec![SubtitleMsg::Reset]);
        assert_eq!(
            errors_rx.try_iter().collect::<Vec<_>>(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn stop_returns_when_no_session_is_running() {
        let dir = std::env::temp_dir().join(format!("tc-asr-idle-stop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let worker = spawn_asr_worker_with(dir, Box::new(|_| {}));
        let (done_tx, done_rx) = unbounded::<()>();
        let stopper = std::thread::spawn(move || {
            worker.stop();
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("AsrWorker::stop deadlocked while the worker was idle");
        stopper.join().unwrap();
    }
}

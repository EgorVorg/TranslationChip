//! The subtitle actor thread and its message types.

use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Select, Sender, unbounded};
use tauri::{AppHandle, Emitter};
use tinyasr::Event;

use super::{Action, SubtitleConfig, SubtitleSnapshot, SubtitleState};
use crate::translate::{TranslateJob, TranslationHandle, TranslationResult};

/// How often finalized lines are checked for expiry.
const TICK: Duration = Duration::from_millis(250);

/// Messages accepted by the subtitle actor.
#[derive(Clone, Debug, PartialEq)]
pub enum SubtitleMsg {
    /// A TinyASR event forwarded by the worker.
    Asr(Event),
    /// New runtime configuration from the settings screen.
    SetConfig(SubtitleConfig),
    /// Clear preliminary and finalized lines.
    Reset,
}

/// Handle for sending messages to the subtitle actor.
#[derive(Clone)]
pub struct SubtitleHandle {
    tx: Sender<SubtitleMsg>,
}

impl SubtitleHandle {
    /// A sender for ASR events and other actor messages.
    pub fn tx(&self) -> Sender<SubtitleMsg> {
        self.tx.clone()
    }

    /// Clears the subtitle state.
    pub fn reset(&self) {
        let _ = self.tx.send(SubtitleMsg::Reset);
    }

    /// Applies a new configuration.
    pub fn set_config(&self, config: SubtitleConfig) {
        let _ = self.tx.send(SubtitleMsg::SetConfig(config));
    }
}

/// Spawns the subtitle actor, emitting snapshots through `app` on the
/// `subtitles` event.
pub fn spawn_subtitle_actor(
    app: AppHandle,
    config: SubtitleConfig,
    rx: Receiver<SubtitleMsg>,
    translation_rx: Receiver<TranslationResult>,
    translation: TranslationHandle,
) -> SubtitleHandle {
    let emit: Box<dyn Fn(SubtitleSnapshot) + Send> = Box::new(move |snapshot| {
        let _ = app.emit("subtitles", &snapshot);
    });
    spawn_subtitle_actor_with(emit, config, rx, translation_rx, translation)
}

/// Spawns the subtitle actor with a custom snapshot sink (used by tests).
///
/// The actor listens both on `rx` (an external ingress, e.g. the sender half
/// created during setup) and on the channel behind [`SubtitleHandle::tx`], so
/// events can be delivered through either sender. `rx` may be disconnected
/// without stopping the actor.
pub fn spawn_subtitle_actor_with(
    emit: Box<dyn Fn(SubtitleSnapshot) + Send>,
    config: SubtitleConfig,
    rx: Receiver<SubtitleMsg>,
    translation_rx: Receiver<TranslationResult>,
    translation: TranslationHandle,
) -> SubtitleHandle {
    let (tx, handle_rx) = unbounded::<SubtitleMsg>();
    let spawned = thread::Builder::new()
        .name("subtitle-actor".to_string())
        .spawn(move || run_actor(emit, config, rx, handle_rx, translation_rx, translation));
    if let Err(error) = spawned {
        panic!("failed to spawn subtitle actor thread: {error}");
    }
    SubtitleHandle { tx }
}

/// What one wake-up of the actor loop selected.
enum Wake {
    Timeout,
    Handle(Option<SubtitleMsg>),
    External(Option<SubtitleMsg>),
    Translation(Option<TranslationResult>),
}

fn run_actor(
    emit: Box<dyn Fn(SubtitleSnapshot) + Send>,
    config: SubtitleConfig,
    external_rx: Receiver<SubtitleMsg>,
    handle_rx: Receiver<SubtitleMsg>,
    translation_rx: Receiver<TranslationResult>,
    translation: TranslationHandle,
) {
    let mut state = SubtitleState::new(config);
    let mut revision = state.revision();
    let mut external_rx = Some(external_rx);
    let mut translation_rx = Some(translation_rx);
    let mut last_tick = Instant::now();

    loop {
        // The receivers are borrowed by `Select` only inside this block, so
        // they can be disabled below when a channel closes.
        let wake = {
            let mut select = Select::new();
            let external = external_rx.as_ref().map(|rx| select.recv(rx));
            let handle = select.recv(&handle_rx);
            let translated = translation_rx.as_ref().map(|rx| select.recv(rx));

            match select.select_timeout(TICK) {
                // No message within the tick interval: expire old lines.
                Err(_) => Wake::Timeout,
                Ok(operation) => {
                    let index = operation.index();
                    if index == handle {
                        Wake::Handle(operation.recv(&handle_rx).ok())
                    } else if Some(index) == external {
                        let rx = external_rx
                            .as_ref()
                            .expect("the selected external receiver still exists");
                        Wake::External(operation.recv(rx).ok())
                    } else if Some(index) == translated {
                        let rx = translation_rx
                            .as_ref()
                            .expect("the selected translation receiver still exists");
                        Wake::Translation(operation.recv(rx).ok())
                    } else {
                        Wake::Timeout
                    }
                }
            }
        };

        match wake {
            Wake::Timeout => {}
            Wake::Handle(Some(message)) => apply_message(&mut state, message, &translation),
            // The last handle (and its senders) are gone.
            Wake::Handle(None) => break,
            Wake::External(Some(message)) => apply_message(&mut state, message, &translation),
            // The setup-time ingress closed; keep serving the handle.
            Wake::External(None) => external_rx = None,
            Wake::Translation(Some(result)) => {
                state.apply_translation(result.id, result.result, Instant::now());
            }
            // The translation worker is gone; subtitles stay usable.
            Wake::Translation(None) => translation_rx = None,
        }

        // Expire lines even when events keep arriving faster than the tick.
        let now = Instant::now();
        if now.saturating_duration_since(last_tick) >= TICK {
            state.tick(now);
            last_tick = now;
        }

        if state.revision() != revision {
            revision = state.revision();
            emit(state.snapshot());
        }
    }
}

fn apply_message(state: &mut SubtitleState, message: SubtitleMsg, translation: &TranslationHandle) {
    match message {
        SubtitleMsg::Asr(event) => {
            for action in state.apply_asr(event, Instant::now()) {
                match action {
                    Action::RequestTranslation { id, text } => {
                        translation.send(TranslateJob { id, text });
                    }
                }
            }
        }
        SubtitleMsg::SetConfig(config) => state.set_config(config),
        SubtitleMsg::Reset => state.reset(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subtitle::{FinalStatus, SubtitleConfig, SubtitleMsg, SubtitleSnapshot};
    use crate::translate::{TranslationResult, Translator, spawn_translation_worker_with};
    use crossbeam_channel::{Receiver, Sender, unbounded};
    use std::time::Duration;
    use tinyasr::{Event, Word};

    fn w(text: &str) -> Word {
        Word {
            text: text.into(),
            start: 0.0,
            end: 0.0,
            join: false,
        }
    }

    fn config(translate: bool, line_ttl: Duration) -> SubtitleConfig {
        SubtitleConfig {
            translate,
            max_lines: 3,
            line_ttl,
        }
    }

    /// A translator that announces the text it was given and then waits until
    /// the test releases it. This makes the job hand-off observable without
    /// racing the actor's translation result.
    struct BlockingTranslator {
        seen: Sender<String>,
        release: Receiver<()>,
    }

    impl Translator for BlockingTranslator {
        fn translate(&self, text: &str) -> Result<String, String> {
            let _ = self.seen.send(text.to_string());
            let _ = self.release.recv();
            Ok("Привет.".into())
        }
    }

    #[test]
    fn actor_emits_partial_then_pending_and_translated() {
        let (sub_tx, sub_rx) = unbounded();
        let (result_tx, result_rx) = unbounded();
        let (seen_tx, seen_rx) = unbounded::<String>();
        let (release_tx, release_rx) = unbounded::<()>();
        let translation = spawn_translation_worker_with(
            Box::new(move || {
                Ok(Box::new(BlockingTranslator {
                    seen: seen_tx,
                    release: release_rx,
                }) as Box<dyn Translator>)
            }),
            result_tx.clone(),
        );
        let (snap_tx, snap_rx) = unbounded::<SubtitleSnapshot>();
        let emit: Box<dyn Fn(SubtitleSnapshot) + Send> = Box::new(move |snapshot| {
            let _ = snap_tx.send(snapshot);
        });
        let _actor = spawn_subtitle_actor_with(
            emit,
            config(true, Duration::from_secs(60)),
            sub_rx,
            result_rx,
            translation,
        );

        // The setup-time ingress receiver passed to the actor is usable too.
        sub_tx
            .send(SubtitleMsg::Asr(Event::Partial {
                open: vec![w("Hello")],
                tail: vec![w("there")],
            }))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.preliminary.as_deref(), Some("Hello there"));
        assert!(snapshot.finals.is_empty());

        sub_tx
            .send(SubtitleMsg::Asr(Event::Commit(vec![
                w("Hello"),
                w("there."),
            ])))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.preliminary, None);
        assert_eq!(snapshot.finals.len(), 1);
        assert_eq!(snapshot.finals[0].english, "Hello there.");
        assert_eq!(snapshot.finals[0].status, FinalStatus::Pending);
        let id = snapshot.finals[0].id;

        // The actor forwarded Action::RequestTranslation as a TranslateJob.
        assert_eq!(
            seen_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "Hello there."
        );
        // The job's id is echoed in the worker's result; the actor applies it.
        result_tx
            .send(TranslationResult {
                id,
                result: Ok("Привет.".into()),
            })
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.finals[0].status, FinalStatus::Translated);
        assert_eq!(snapshot.finals[0].russian.as_deref(), Some("Привет."));
        // Let the fake translator return the same text, so nothing changes.
        let _ = release_tx.send(());
    }

    #[test]
    fn actor_handles_reset_and_set_config() {
        let (_sub_tx, sub_rx) = unbounded();
        let (result_tx, result_rx) = unbounded();
        let (seen_tx, seen_rx) = unbounded::<String>();
        let (release_tx, release_rx) = unbounded::<()>();
        let translation = spawn_translation_worker_with(
            Box::new(move || {
                Ok(Box::new(BlockingTranslator {
                    seen: seen_tx,
                    release: release_rx,
                }) as Box<dyn Translator>)
            }),
            result_tx.clone(),
        );
        let (snap_tx, snap_rx) = unbounded::<SubtitleSnapshot>();
        let emit: Box<dyn Fn(SubtitleSnapshot) + Send> = Box::new(move |snapshot| {
            let _ = snap_tx.send(snapshot);
        });
        let actor = spawn_subtitle_actor_with(
            emit,
            config(false, Duration::from_secs(60)),
            sub_rx,
            result_rx,
            translation,
        );

        actor
            .tx()
            .send(SubtitleMsg::Asr(Event::Partial {
                open: vec![w("open")],
                tail: vec![],
            }))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.preliminary.as_deref(), Some("open"));

        actor.reset();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(snapshot.finals.is_empty());
        assert_eq!(snapshot.preliminary, None);

        actor
            .tx()
            .send(SubtitleMsg::Asr(Event::Commit(vec![w("Hi.")])))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.finals[0].status, FinalStatus::EnglishOnly);

        actor.set_config(config(true, Duration::from_secs(60)));
        actor
            .tx()
            .send(SubtitleMsg::Asr(Event::Commit(vec![w("Again.")])))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.finals.len(), 2);
        assert_eq!(snapshot.finals[1].english, "Again.");
        assert_eq!(snapshot.finals[1].status, FinalStatus::Pending);
        assert_eq!(
            seen_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "Again."
        );
        let _ = release_tx.send(());
    }

    #[test]
    fn actor_emits_snapshot_when_set_config_trims_and_converts_lines() {
        let (_sub_tx, sub_rx) = unbounded();
        let (result_tx, result_rx) = unbounded();
        let (seen_tx, seen_rx) = unbounded::<String>();
        let (release_tx, release_rx) = unbounded::<()>();
        let translation = spawn_translation_worker_with(
            Box::new(move || {
                Ok(Box::new(BlockingTranslator {
                    seen: seen_tx,
                    release: release_rx,
                }) as Box<dyn Translator>)
            }),
            result_tx.clone(),
        );
        let (snap_tx, snap_rx) = unbounded::<SubtitleSnapshot>();
        let emit: Box<dyn Fn(SubtitleSnapshot) + Send> = Box::new(move |snapshot| {
            let _ = snap_tx.send(snapshot);
        });
        let actor = spawn_subtitle_actor_with(
            emit,
            config(true, Duration::from_secs(60)),
            sub_rx,
            result_rx,
            translation,
        );

        actor
            .tx()
            .send(SubtitleMsg::Asr(Event::Commit(vec![w("First.")])))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.finals[0].status, FinalStatus::Pending);
        assert_eq!(
            seen_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            "First."
        );

        actor
            .tx()
            .send(SubtitleMsg::Asr(Event::Commit(vec![w("Second.")])))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.finals.len(), 2);
        assert!(
            snapshot
                .finals
                .iter()
                .all(|line| line.status == FinalStatus::Pending)
        );

        // Turning translation off while shrinking the line limit must emit a
        // snapshot with the trimmed, converted line right away.
        actor.set_config(SubtitleConfig {
            translate: false,
            max_lines: 1,
            line_ttl: Duration::from_secs(60),
        });
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.finals.len(), 1);
        assert_eq!(snapshot.finals[0].english, "Second.");
        assert_eq!(snapshot.finals[0].status, FinalStatus::EnglishOnly);
        assert_eq!(snapshot.finals[0].russian, None);

        let _ = release_tx.send(());
    }

    #[test]
    fn actor_ticks_expired_lines() {
        let (_sub_tx, sub_rx) = unbounded();
        let (result_tx, result_rx) = unbounded();
        let translation =
            spawn_translation_worker_with(Box::new(|| Err("not used".into())), result_tx);
        let (snap_tx, snap_rx) = unbounded::<SubtitleSnapshot>();
        let emit: Box<dyn Fn(SubtitleSnapshot) + Send> = Box::new(move |snapshot| {
            let _ = snap_tx.send(snapshot);
        });
        let actor = spawn_subtitle_actor_with(
            emit,
            config(false, Duration::from_millis(100)),
            sub_rx,
            result_rx,
            translation,
        );

        actor
            .tx()
            .send(SubtitleMsg::Asr(Event::Commit(vec![w("old.")])))
            .unwrap();
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(snapshot.finals.len(), 1);

        // The 250 ms tick removes the line and emits the changed snapshot.
        let snapshot = snap_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(snapshot.finals.is_empty(), "tick must expire the line");
    }
}

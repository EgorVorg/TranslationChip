//! Subtitle state machine: preliminary lines and finalized lines, plus the
//! actor thread that owns it.

pub mod actor;

pub use actor::{SubtitleHandle, SubtitleMsg, spawn_subtitle_actor, spawn_subtitle_actor_with};

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tinyasr::Event;

use crate::asr::join_words;
use crate::settings::Settings;

/// Runtime configuration of the subtitle state machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubtitleConfig {
    /// Whether finalized lines are translated into Russian.
    pub translate: bool,
    /// Maximum number of finalized lines kept on screen.
    pub max_lines: usize,
    /// How long a finalized line stays on screen.
    pub line_ttl: Duration,
}

impl From<&Settings> for SubtitleConfig {
    fn from(settings: &Settings) -> Self {
        Self {
            translate: settings.translate,
            max_lines: settings.max_lines,
            line_ttl: Duration::from_secs(settings.line_ttl_secs),
        }
    }
}

/// Processing state of a finalized subtitle line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinalStatus {
    EnglishOnly,
    Pending,
    Translated,
    Failed,
}

/// A finalized (committed) sentence shown in the overlay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FinalLine {
    pub id: u64,
    pub english: String,
    pub russian: Option<String>,
    pub status: FinalStatus,
    /// When the line was committed. Runtime-only, never serialized.
    #[serde(skip, default = "Instant::now")]
    pub created_at: Instant,
}

/// Full subtitle state emitted to the frontend on the `subtitles` event.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubtitleSnapshot {
    pub finals: Vec<FinalLine>,
    pub preliminary: Option<String>,
}

/// Side effects requested by the state machine after an ASR event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    RequestTranslation { id: u64, text: String },
}

/// The subtitle state machine: preliminary text plus finalized lines.
///
/// Pure and single-threaded; the actor owns one instance and feeds it ASR
/// events, translation results and periodic ticks.
pub struct SubtitleState {
    config: SubtitleConfig,
    finals: Vec<FinalLine>,
    preliminary: Option<String>,
    next_id: u64,
    /// Bumped whenever the public snapshot changes.
    revision: u64,
}

impl SubtitleState {
    /// Creates an empty state.
    pub fn new(config: SubtitleConfig) -> Self {
        Self {
            config,
            finals: Vec::new(),
            preliminary: None,
            next_id: 1,
            revision: 0,
        }
    }

    /// Applies one TinyASR event and returns the requested side effects.
    pub fn apply_asr(&mut self, event: Event, now: Instant) -> Vec<Action> {
        match event {
            Event::Partial { open, tail } => {
                let mut words = open;
                words.extend(tail);
                let text = join_words(&words);
                let preliminary = if text.is_empty() { None } else { Some(text) };
                if self.preliminary != preliminary {
                    self.preliminary = preliminary;
                    self.revision += 1;
                }
                Vec::new()
            }
            Event::Commit(words) => {
                let english = join_words(&words);
                if english.is_empty() {
                    return Vec::new();
                }
                self.preliminary = None;
                let id = self.next_id;
                self.next_id += 1;
                let (status, action) = if self.config.translate {
                    (
                        FinalStatus::Pending,
                        Some(Action::RequestTranslation {
                            id,
                            text: english.clone(),
                        }),
                    )
                } else {
                    (FinalStatus::EnglishOnly, None)
                };
                self.finals.push(FinalLine {
                    id,
                    english,
                    russian: None,
                    status,
                    created_at: now,
                });
                let max_lines = self.config.max_lines;
                if self.finals.len() > max_lines {
                    let excess = self.finals.len() - max_lines;
                    self.finals.drain(..excess);
                }
                self.revision += 1;
                // A line that was trimmed immediately (max_lines == 0) must
                // not trigger a translation nobody can see.
                match action {
                    Some(action) if self.finals.iter().any(|line| line.id == id) => vec![action],
                    _ => Vec::new(),
                }
            }
            // End-of-turn probabilities and tinypar replacements are
            // diagnostics and do not change the displayed state.
            Event::Eou { .. } | Event::Replace(_) => Vec::new(),
        }
    }

    /// Applies the translation result for a finalized line.
    pub fn apply_translation(&mut self, id: u64, result: Result<String, String>, _now: Instant) {
        if !self.config.translate {
            return;
        }
        let Some(line) = self.finals.iter_mut().find(|line| line.id == id) else {
            return;
        };
        let (status, russian) = match result {
            Ok(text) => (FinalStatus::Translated, Some(text)),
            Err(_) => (FinalStatus::Failed, None),
        };
        if line.status != status || line.russian != russian {
            line.status = status;
            line.russian = russian;
            self.revision += 1;
        }
    }

    /// Removes finalized lines older than the configured TTL.
    pub fn tick(&mut self, now: Instant) {
        let ttl = self.config.line_ttl;
        let before = self.finals.len();
        self.finals
            .retain(|line| now.saturating_duration_since(line.created_at) <= ttl);
        if self.finals.len() != before {
            self.revision += 1;
        }
    }

    /// Current display state.
    pub fn snapshot(&self) -> SubtitleSnapshot {
        SubtitleSnapshot {
            finals: self.finals.clone(),
            preliminary: self.preliminary.clone(),
        }
    }

    /// Clears preliminary and finalized lines. Line ids stay monotonic so
    /// late translation results from a previous session cannot hit new lines.
    pub fn reset(&mut self) {
        if !self.finals.is_empty() || self.preliminary.is_some() {
            self.finals.clear();
            self.preliminary = None;
            self.revision += 1;
        }
    }

    /// Replaces the runtime configuration and applies it to the lines already
    /// on screen.
    ///
    /// Shrinking `max_lines` drops the oldest finalized lines right away.
    /// Turning translation off converts still-`Pending` lines to
    /// `EnglishOnly` and clears their (never displayed) Russian text, so they
    /// do not sit on screen as "…" until they expire. Late translation results
    /// are already ignored while translation is off.
    pub fn set_config(&mut self, config: SubtitleConfig) {
        self.config = config;
        let mut changed = false;

        if self.finals.len() > self.config.max_lines {
            let excess = self.finals.len() - self.config.max_lines;
            self.finals.drain(..excess);
            changed = true;
        }

        if !self.config.translate {
            for line in &mut self.finals {
                if line.status == FinalStatus::Pending {
                    line.status = FinalStatus::EnglishOnly;
                    line.russian = None;
                    changed = true;
                }
            }
        }

        if changed {
            self.revision += 1;
        }
    }

    /// Snapshot revision; changes exactly when [`SubtitleState::snapshot`] does.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use std::time::{Duration, Instant};
    use tinyasr::{Event, Word};

    fn w(text: &str) -> Word {
        Word {
            text: text.into(),
            start: 0.0,
            end: 0.0,
            join: false,
        }
    }

    fn joined(text: &str) -> Word {
        Word {
            join: true,
            ..w(text)
        }
    }

    fn cfg(translate: bool) -> SubtitleConfig {
        SubtitleConfig {
            translate,
            max_lines: 3,
            line_ttl: Duration::from_secs(12),
        }
    }

    #[test]
    fn partial_becomes_preliminary_and_commit_becomes_final() {
        let cfg = SubtitleConfig {
            translate: true,
            max_lines: 3,
            line_ttl: Duration::from_secs(12),
        };
        let mut s = SubtitleState::new(cfg);
        let now = Instant::now();
        s.apply_asr(
            Event::Partial {
                open: vec![w("Hello")],
                tail: vec![w("there")],
            },
            now,
        );
        assert_eq!(s.snapshot().preliminary.as_deref(), Some("Hello there"));
        let actions = s.apply_asr(Event::Commit(vec![w("Hello"), w("there.")]), now);
        let snap = s.snapshot();
        assert_eq!(snap.preliminary, None);
        assert_eq!(snap.finals.len(), 1);
        assert_eq!(snap.finals[0].english, "Hello there.");
        assert_eq!(snap.finals[0].status, FinalStatus::Pending);
        assert_eq!(
            actions,
            vec![Action::RequestTranslation {
                id: snap.finals[0].id,
                text: "Hello there.".into()
            }]
        );
    }

    #[test]
    fn translation_off_keeps_english() {
        let cfg = SubtitleConfig {
            translate: false,
            max_lines: 3,
            line_ttl: Duration::from_secs(12),
        };
        let mut s = SubtitleState::new(cfg);
        let actions = s.apply_asr(Event::Commit(vec![w("Hi.")]), Instant::now());
        assert!(actions.is_empty());
        assert_eq!(s.snapshot().finals[0].status, FinalStatus::EnglishOnly);
    }

    #[test]
    fn translation_result_and_failure() {
        let cfg = SubtitleConfig {
            translate: true,
            max_lines: 3,
            line_ttl: Duration::from_secs(12),
        };
        let mut s = SubtitleState::new(cfg);
        let now = Instant::now();
        s.apply_asr(Event::Commit(vec![w("Hi.")]), now);
        let id = s.snapshot().finals[0].id;
        s.apply_translation(id, Ok("Привет.".into()), now);
        assert_eq!(s.snapshot().finals[0].status, FinalStatus::Translated);
        assert_eq!(s.snapshot().finals[0].russian.as_deref(), Some("Привет."));
        s.apply_translation(id, Err("boom".into()), now);
        assert_eq!(s.snapshot().finals[0].status, FinalStatus::Failed);
        assert_eq!(s.snapshot().finals[0].english, "Hi.");
        assert_eq!(s.snapshot().finals[0].russian, None);
    }

    #[test]
    fn max_lines_and_expiry() {
        let cfg = SubtitleConfig {
            translate: false,
            max_lines: 3,
            line_ttl: Duration::from_secs(12),
        };
        let mut s = SubtitleState::new(cfg);
        let now = Instant::now();
        for i in 0..4 {
            s.apply_asr(Event::Commit(vec![w(&format!("s{i}."))]), now);
        }
        let snap = s.snapshot();
        assert_eq!(snap.finals.len(), 3);
        assert_eq!(
            snap.finals
                .iter()
                .map(|f| f.english.as_str())
                .collect::<Vec<_>>(),
            vec!["s1.", "s2.", "s3."]
        );
        s.tick(now + Duration::from_secs(13));
        assert!(s.snapshot().finals.is_empty());
    }

    #[test]
    fn partial_replaces_preliminary_and_empty_partial_clears_it() {
        let mut s = SubtitleState::new(cfg(true));
        let now = Instant::now();
        s.apply_asr(
            Event::Partial {
                open: vec![w("Hello")],
                tail: vec![],
            },
            now,
        );
        assert_eq!(s.snapshot().preliminary.as_deref(), Some("Hello"));
        s.apply_asr(
            Event::Partial {
                open: vec![w("How")],
                tail: vec![w("are"), w("you?")],
            },
            now,
        );
        assert_eq!(s.snapshot().preliminary.as_deref(), Some("How are you?"));
        s.apply_asr(
            Event::Partial {
                open: vec![],
                tail: vec![],
            },
            now,
        );
        assert_eq!(s.snapshot().preliminary, None);
        assert!(s.snapshot().finals.is_empty());
    }

    #[test]
    fn partial_uses_join_flag() {
        let mut s = SubtitleState::new(cfg(false));
        let now = Instant::now();
        s.apply_asr(
            Event::Partial {
                open: vec![w("Hello")],
                tail: vec![joined("!"), w("there")],
            },
            now,
        );
        assert_eq!(s.snapshot().preliminary.as_deref(), Some("Hello! there"));
    }

    #[test]
    fn empty_commit_is_ignored() {
        let mut s = SubtitleState::new(cfg(true));
        let now = Instant::now();
        s.apply_asr(
            Event::Partial {
                open: vec![w("Hello")],
                tail: vec![],
            },
            now,
        );
        let actions = s.apply_asr(Event::Commit(vec![]), now);
        assert!(actions.is_empty());
        let snap = s.snapshot();
        assert_eq!(snap.preliminary.as_deref(), Some("Hello"));
        assert!(snap.finals.is_empty());
    }

    #[test]
    fn eou_and_replace_are_ignored() {
        let mut s = SubtitleState::new(cfg(true));
        let now = Instant::now();
        s.apply_asr(Event::Eou { at: 1.0, p: 0.9 }, now);
        s.apply_asr(Event::Replace(vec![w("replacement")]), now);
        let snap = s.snapshot();
        assert!(snap.finals.is_empty());
        assert_eq!(snap.preliminary, None);
    }

    #[test]
    fn unknown_translation_id_is_ignored() {
        let mut s = SubtitleState::new(cfg(true));
        let now = Instant::now();
        s.apply_asr(Event::Commit(vec![w("Hi.")]), now);
        let id = s.snapshot().finals[0].id;
        s.apply_translation(id + 100, Ok("Привет.".into()), now);
        let snap = s.snapshot();
        assert_eq!(snap.finals[0].status, FinalStatus::Pending);
        assert_eq!(snap.finals[0].russian, None);
    }

    #[test]
    fn translation_results_are_ignored_when_translation_is_off() {
        let mut s = SubtitleState::new(cfg(false));
        let now = Instant::now();
        s.apply_asr(Event::Commit(vec![w("Hi.")]), now);
        let id = s.snapshot().finals[0].id;
        s.apply_translation(id, Ok("Привет.".into()), now);
        let snap = s.snapshot();
        assert_eq!(snap.finals[0].status, FinalStatus::EnglishOnly);
        assert_eq!(snap.finals[0].russian, None);

        // Turning translation off later also makes pending results inert.
        let mut s = SubtitleState::new(cfg(true));
        s.apply_asr(Event::Commit(vec![w("Hi.")]), now);
        let id = s.snapshot().finals[0].id;
        s.set_config(cfg(false));
        s.apply_translation(id, Ok("Привет.".into()), now);
        let snap = s.snapshot();
        // The pending line is converted when translation is switched off.
        assert_eq!(snap.finals[0].status, FinalStatus::EnglishOnly);
        assert_eq!(snap.finals[0].russian, None);
    }

    #[test]
    fn set_config_shrinks_finals_when_max_lines_shrinks() {
        let mut s = SubtitleState::new(SubtitleConfig {
            translate: false,
            max_lines: 4,
            line_ttl: Duration::from_secs(12),
        });
        let now = Instant::now();
        for i in 0..4 {
            s.apply_asr(Event::Commit(vec![w(&format!("s{i}."))]), now);
        }
        let revision = s.revision();
        let ids: Vec<u64> = s.snapshot().finals.iter().map(|line| line.id).collect();

        s.set_config(SubtitleConfig {
            translate: false,
            max_lines: 2,
            line_ttl: Duration::from_secs(12),
        });

        let snap = s.snapshot();
        assert_eq!(
            snap.finals
                .iter()
                .map(|f| f.english.as_str())
                .collect::<Vec<_>>(),
            vec!["s2.", "s3."]
        );
        // The surviving lines keep their ids and the id sequence stays monotonic.
        assert_eq!(snap.finals[0].id, ids[2]);
        assert_eq!(snap.finals[1].id, ids[3]);
        assert!(s.revision() > revision, "trimming must emit a snapshot");

        s.apply_asr(Event::Commit(vec![w("s4.")]), now);
        let next_id = s.snapshot().finals.last().unwrap().id;
        assert!(next_id > ids[3], "ids must not repeat after trimming");
    }

    #[test]
    fn set_config_without_visible_change_keeps_revision() {
        let mut s = SubtitleState::new(cfg(false));
        let now = Instant::now();
        s.apply_asr(Event::Commit(vec![w("One.")]), now);
        s.apply_asr(Event::Commit(vec![w("Two.")]), now);
        let revision = s.revision();

        // Growing the line budget does not change what is on screen.
        s.set_config(SubtitleConfig {
            translate: false,
            max_lines: 5,
            line_ttl: Duration::from_secs(12),
        });
        assert_eq!(s.revision(), revision);
        assert_eq!(s.snapshot().finals.len(), 2);
    }

    #[test]
    fn set_config_translation_off_converts_pending_lines() {
        let mut s = SubtitleState::new(cfg(true));
        let now = Instant::now();
        s.apply_asr(Event::Commit(vec![w("One.")]), now);
        s.apply_asr(Event::Commit(vec![w("Two.")]), now);
        let ids: Vec<u64> = s.snapshot().finals.iter().map(|line| line.id).collect();
        assert!(
            s.snapshot()
                .finals
                .iter()
                .all(|line| line.status == FinalStatus::Pending)
        );
        let revision = s.revision();

        s.set_config(cfg(false));
        let snap = s.snapshot();
        assert!(
            snap.finals
                .iter()
                .all(|line| line.status == FinalStatus::EnglishOnly)
        );
        assert!(snap.finals.iter().all(|line| line.russian.is_none()));
        assert_eq!(
            snap.finals.iter().map(|line| line.id).collect::<Vec<_>>(),
            ids
        );
        assert!(
            s.revision() > revision,
            "converted pending lines must emit a snapshot"
        );

        // A late translation result for a converted line is ignored.
        s.apply_translation(ids[0], Ok("Один.".into()), now);
        let snap = s.snapshot();
        assert_eq!(snap.finals[0].status, FinalStatus::EnglishOnly);
        assert_eq!(snap.finals[0].russian, None);
    }

    #[test]
    fn expiry_removes_only_expired_lines() {
        let mut s = SubtitleState::new(cfg(false));
        let now = Instant::now();
        s.apply_asr(Event::Commit(vec![w("old.")]), now);
        s.apply_asr(Event::Commit(vec![w("new.")]), now + Duration::from_secs(5));
        s.tick(now + Duration::from_secs(13));
        let snap = s.snapshot();
        assert_eq!(snap.finals.len(), 1);
        assert_eq!(snap.finals[0].english, "new.");
        s.tick(now + Duration::from_secs(18));
        assert!(s.snapshot().finals.is_empty());
    }

    #[test]
    fn reset_clears_state_and_keeps_ids_unique() {
        let mut s = SubtitleState::new(cfg(true));
        let now = Instant::now();
        s.apply_asr(
            Event::Partial {
                open: vec![w("open")],
                tail: vec![],
            },
            now,
        );
        s.apply_asr(Event::Commit(vec![w("Hi.")]), now);
        let first = s.snapshot().finals[0].id;
        s.reset();
        let snap = s.snapshot();
        assert!(snap.finals.is_empty());
        assert_eq!(snap.preliminary, None);
        s.apply_asr(Event::Commit(vec![w("Again.")]), now);
        let next = s.snapshot().finals[0].id;
        assert!(next > first, "ids must not repeat after reset");
    }

    #[test]
    fn config_is_built_from_settings() {
        let settings = Settings::default();
        assert_eq!(
            SubtitleConfig::from(&settings),
            SubtitleConfig {
                translate: true,
                max_lines: 3,
                line_ttl: Duration::from_secs(12),
            }
        );
        let settings = Settings {
            translate: false,
            max_lines: 1,
            line_ttl_secs: 4,
            ..Settings::default()
        };
        assert_eq!(
            SubtitleConfig::from(&settings),
            SubtitleConfig {
                translate: false,
                max_lines: 1,
                line_ttl: Duration::from_secs(4),
            }
        );
    }

    #[test]
    fn snapshot_serializes_without_created_at() {
        let mut s = SubtitleState::new(cfg(true));
        let now = Instant::now();
        s.apply_asr(Event::Commit(vec![w("Hi.")]), now);
        let json = serde_json::to_value(s.snapshot()).unwrap();
        assert!(json["preliminary"].is_null());
        assert_eq!(json["finals"][0]["english"], "Hi.");
        assert!(json["finals"][0]["russian"].is_null());
        assert_eq!(json["finals"][0]["status"], "pending");
        assert!(
            json["finals"][0].get("created_at").is_none(),
            "created_at is a runtime-only field"
        );

        for (status, expected) in [
            (FinalStatus::EnglishOnly, "english_only"),
            (FinalStatus::Pending, "pending"),
            (FinalStatus::Translated, "translated"),
            (FinalStatus::Failed, "failed"),
        ] {
            assert_eq!(
                serde_json::to_value(status).unwrap(),
                serde_json::json!(expected)
            );
        }
    }
}

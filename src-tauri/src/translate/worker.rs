//! Background translation worker.
//!
//! The worker owns a [`Translator`] created lazily on the first job. If the
//! translator cannot be created, every job receives the same error instead of
//! crashing the application.

use std::path::PathBuf;
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};

use super::{Ct2Translator, Translator};

/// A request to translate one finalized sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslateJob {
    pub id: u64,
    pub text: String,
}

/// The translation result for the job with the given id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationResult {
    pub id: u64,
    pub result: Result<String, String>,
}

/// Handle for submitting translation jobs to the worker thread.
#[derive(Clone)]
pub struct TranslationHandle {
    jobs: Sender<TranslateJob>,
}

impl TranslationHandle {
    /// Queues a job. Sending never blocks; a missing worker is ignored.
    pub fn send(&self, job: TranslateJob) {
        let _ = self.jobs.send(job);
    }
}

/// Spawns a translation worker with a custom translator factory.
///
/// The factory is called once, when the first job arrives. Its error (or the
/// per-job translation error) is returned to the caller for the corresponding
/// job id. `results` receives one [`TranslationResult`] per job.
pub fn spawn_translation_worker_with(
    factory: Box<dyn FnOnce() -> Result<Box<dyn Translator>, String> + Send>,
    results: Sender<TranslationResult>,
) -> TranslationHandle {
    let (jobs, job_rx) = unbounded::<TranslateJob>();
    let spawned = thread::Builder::new()
        .name("translation-worker".to_string())
        .spawn(move || run_worker(factory, job_rx, results));
    if let Err(error) = spawned {
        panic!("failed to spawn translation worker thread: {error}");
    }
    TranslationHandle { jobs }
}

/// Spawns a translation worker backed by the CTranslate2 model in `model_dir`.
pub fn spawn_translation_worker(
    model_dir: PathBuf,
    threads: usize,
    results: Sender<TranslationResult>,
) -> TranslationHandle {
    spawn_translation_worker_with(
        Box::new(move || {
            let translator = Ct2Translator::new(&model_dir, threads)?;
            Ok(Box::new(translator) as Box<dyn Translator>)
        }),
        results,
    )
}

fn run_worker(
    factory: Box<dyn FnOnce() -> Result<Box<dyn Translator>, String> + Send>,
    jobs: Receiver<TranslateJob>,
    results: Sender<TranslationResult>,
) {
    let mut factory = Some(factory);
    let mut translator: Option<Result<Box<dyn Translator>, String>> = None;

    for job in jobs {
        let loaded = translator.get_or_insert_with(|| {
            let factory = factory
                .take()
                .expect("translation factory must only be called once");
            factory()
        });
        let result = match loaded {
            Ok(translator) => translator.translate(&job.text),
            Err(error) => Err(error.clone()),
        };
        if results
            .send(TranslationResult { id: job.id, result })
            .is_err()
        {
            // Nobody is listening for results any more.
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    struct Echo;
    impl Translator for Echo {
        fn translate(&self, text: &str) -> Result<String, String> {
            Ok(format!("ru:{text}"))
        }
    }

    #[test]
    fn worker_returns_result_with_id() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let handle = spawn_translation_worker_with(
            Box::new(|| Ok(Box::new(Echo) as Box<dyn Translator>)),
            tx,
        );
        handle.send(TranslateJob {
            id: 7,
            text: "hi".into(),
        });
        let r = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            r,
            TranslationResult {
                id: 7,
                result: Ok("ru:hi".into())
            }
        );
    }

    #[test]
    fn worker_reports_model_failure() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let handle = spawn_translation_worker_with(Box::new(|| Err("no model".into())), tx);
        handle.send(TranslateJob {
            id: 1,
            text: "x".into(),
        });
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap().result,
            Err("no model".into())
        );
    }

    #[test]
    fn worker_initialises_lazily_and_once() {
        let calls = Arc::new(AtomicUsize::new(0));
        let factory_calls = Arc::clone(&calls);
        let (tx, rx) = crossbeam_channel::unbounded();
        let handle = spawn_translation_worker_with(
            Box::new(move || {
                factory_calls.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(Echo) as Box<dyn Translator>)
            }),
            tx,
        );

        // No job has been submitted yet, so the factory must not have run.
        assert_eq!(calls.load(Ordering::SeqCst), 0);

        handle.send(TranslateJob {
            id: 1,
            text: "one".into(),
        });
        handle.send(TranslateJob {
            id: 2,
            text: "two".into(),
        });
        let first = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let second = rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            first,
            TranslationResult {
                id: 1,
                result: Ok("ru:one".into())
            }
        );
        assert_eq!(
            second,
            TranslationResult {
                id: 2,
                result: Ok("ru:two".into())
            }
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}

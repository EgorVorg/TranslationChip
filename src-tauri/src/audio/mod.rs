//! Audio capture: source enumeration, per-process loopback and DSP.

pub mod capture;
pub mod resample;
pub mod sessions;

pub use capture::{CaptureHandle, process_alive, resolve_pid, start_capture};
pub use resample::{Chunker, Resampler, downmix};
pub use sessions::{dedupe_sources, list_sources};

use serde::{Deserialize, Serialize};

/// A capturable audio endpoint together with the process currently using it.
///
/// Enumeration of sources is implemented in Task 5; this task only defines the
/// serialized shape shared between settings and the backend.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioSource {
    /// Stable identifier of the render endpoint (e.g. the WASAPI device ID).
    pub endpoint_id: String,
    /// Friendly device name reported by Windows.
    pub endpoint_name: String,
    /// Name of the process owning the audio session.
    pub process_name: String,
    /// Process id owning the audio session.
    pub pid: u32,
    /// Human-readable label shown in the settings UI.
    pub display_name: String,
}

impl From<&AudioSource> for AudioSource {
    fn from(source: &AudioSource) -> Self {
        source.clone()
    }
}

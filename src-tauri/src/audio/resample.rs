//! Streaming DSP helpers for the capture pipeline: channel downmix,
//! windowed-sinc resampling and fixed-size chunking.

/// Number of input samples on each side of the interpolation point.
const HALF: usize = 32;
/// Total number of FIR taps.
const TAPS: usize = 2 * HALF + 1;
/// Number of fractional phases in the precomputed FIR table.
const PHASES: usize = 512;

/// Averages every frame's channels into mono.
///
/// `channels` is the number of interleaved channels in `samples`. A trailing
/// partial frame is averaged over the channels that are present.
pub fn downmix(samples: &[f32], channels: u16) -> Vec<f32> {
    if channels == 0 {
        return Vec::new();
    }
    let channels = channels as usize;
    samples
        .chunks(channels)
        .map(|frame| frame.iter().copied().sum::<f32>() / frame.len() as f32)
        .collect()
}

/// A streaming windowed-sinc resampler.
///
/// The FIR kernel is a Blackman-windowed sinc whose cutoff is 45% of the lower
/// of the two sample rates (7.2 kHz for a 16 kHz output). A precomputed table
/// holds one kernel per fractional phase and the phase between adjacent table
/// rows is linearly interpolated. When the rates match, samples pass through
/// unchanged.
pub struct Resampler {
    in_rate: u32,
    out_rate: u32,
    /// Input samples advanced per output sample.
    step: f64,
    /// One FIR row per phase, including the phase `1.0` row needed for
    /// interpolation at the top of the table.
    filters: Vec<[f64; TAPS]>,
    /// Inputs not yet consumed, starting at absolute sample `buffer_start`.
    buffer: Vec<f32>,
    buffer_start: i64,
    /// Index of the next output sample to produce.
    next_out: u64,
}

impl Resampler {
    /// Creates a resampler from `in_rate` to `out_rate` (Hz).
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        let passthrough = in_rate == out_rate || in_rate == 0 || out_rate == 0;
        let step = if out_rate == 0 {
            1.0
        } else {
            in_rate as f64 / out_rate as f64
        };
        let filters = if passthrough {
            Vec::new()
        } else {
            build_filters(in_rate, out_rate)
        };

        Self {
            in_rate,
            out_rate,
            step,
            filters,
            buffer: Vec::new(),
            buffer_start: 0,
            next_out: 0,
        }
    }

    /// Consumes `input` and returns every output sample that can be computed
    /// from the audio received so far.
    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.in_rate == self.out_rate || self.filters.is_empty() {
            return input.to_vec();
        }

        self.buffer.extend_from_slice(input);
        let total_end = self.buffer_start + self.buffer.len() as i64;
        let mut out = Vec::new();

        loop {
            let pos = self.next_out as f64 * self.step;
            let center = pos.floor() as i64;
            // The kernel needs `HALF` samples after the interpolation point.
            if center + HALF as i64 >= total_end {
                break;
            }

            let frac = pos - center as f64;
            let phase = frac * PHASES as f64;
            let p0 = (phase.floor() as usize).min(PHASES);
            let p1 = (p0 + 1).min(PHASES);
            let mix = phase - p0 as f64;
            let lower = &self.filters[p0];
            let upper = &self.filters[p1];

            let first = center - HALF as i64;
            let mut sum = 0.0f64;
            for j in 0..TAPS {
                let idx = first + j as i64;
                if idx < 0 {
                    continue;
                }
                let offset = idx - self.buffer_start;
                if offset < 0 {
                    continue;
                }
                let sample = self.buffer[offset as usize] as f64;
                let weight = lower[j] * (1.0 - mix) + upper[j] * mix;
                sum += sample * weight;
            }
            out.push(sum as f32);
            self.next_out += 1;
        }

        // Drop input that no future output can reference.
        let next_pos = self.next_out as f64 * self.step;
        let keep_from = next_pos.floor() as i64 - HALF as i64;
        if keep_from > self.buffer_start {
            let drop = (keep_from - self.buffer_start).min(self.buffer.len() as i64) as usize;
            self.buffer.drain(..drop);
            self.buffer_start += drop as i64;
        }

        out
    }
}

/// Builds the Blackman-windowed sinc FIR for every fractional phase.
fn build_filters(in_rate: u32, out_rate: u32) -> Vec<[f64; TAPS]> {
    use std::f64::consts::PI;

    let cutoff = 0.45 * in_rate.min(out_rate) as f64;
    let cutoff_cycles = cutoff / in_rate as f64;
    let half = HALF as f64;

    (0..=PHASES)
        .map(|phase| {
            let frac = phase as f64 / PHASES as f64;
            let mut taps = [0.0f64; TAPS];
            for (j, tap) in taps.iter_mut().enumerate() {
                // Input sample index is `center - HALF + j`, so its distance
                // from the interpolation point is `frac + HALF - j`.
                let u = frac + half - j as f64;
                if u.abs() > half {
                    continue;
                }
                let x = 2.0 * cutoff_cycles * u;
                let sinc = if x.abs() < 1e-12 {
                    1.0
                } else {
                    (PI * x).sin() / (PI * x)
                };
                let window =
                    0.42 + 0.5 * (PI * u / half).cos() + 0.08 * (2.0 * PI * u / half).cos();
                *tap = 2.0 * cutoff_cycles * sinc * window;
            }
            taps
        })
        .collect()
}

/// Reassembles arbitrarily sized input into fixed-length chunks.
pub struct Chunker {
    len: usize,
    buffer: Vec<f32>,
}

impl Chunker {
    /// Creates a chunker that emits chunks of `len` samples.
    pub fn new(len: usize) -> Self {
        Self {
            len,
            buffer: Vec::with_capacity(len),
        }
    }

    /// Adds samples to the pending buffer and returns every complete chunk.
    pub fn push(&mut self, samples: &[f32]) -> Vec<Vec<f32>> {
        let mut chunks = Vec::new();
        if self.len == 0 {
            return chunks;
        }
        self.buffer.extend_from_slice(samples);
        while self.buffer.len() >= self.len {
            let mut chunk = Vec::with_capacity(self.len);
            chunk.extend(self.buffer.drain(..self.len));
            chunks.push(chunk);
        }
        chunks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_averages_channels() {
        assert_eq!(downmix(&[1.0, 0.5, -1.0, -0.5], 2), vec![0.75, -0.75]);
        assert_eq!(downmix(&[0.25, 0.75], 1), vec![0.25, 0.75]);
    }

    #[test]
    fn resamples_48k_to_16k() {
        let mut r = Resampler::new(48_000, 16_000);
        let input: Vec<f32> = (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let out = r.process(&input);
        assert!((out.len() as i32 - 16_000).abs() <= 64);
        let rms =
            (out[2000..].iter().map(|x| x * x).sum::<f32>() / (out.len() - 2000) as f32).sqrt();
        assert!(rms > 0.5, "1 kHz passband, rms={rms}");

        let mut r = Resampler::new(48_000, 16_000);
        let input: Vec<f32> = (0..48_000)
            .map(|i| (2.0 * std::f32::consts::PI * 20_000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let out = r.process(&input);
        let rms =
            (out[2000..].iter().map(|x| x * x).sum::<f32>() / (out.len() - 2000) as f32).sqrt();
        assert!(rms < 0.05, "20 kHz stopband, rms={rms}");
    }

    #[test]
    fn chunker_emits_fixed_chunks() {
        let mut c = Chunker::new(320);
        assert_eq!(c.push(&vec![0.0; 500]), vec![vec![0.0; 320]]); // осталось 180
        assert_eq!(c.push(&vec![0.0; 200]).len(), 1); // 380 -> 1 чанк, осталось 60
        assert_eq!(c.push(&vec![0.0; 260]).len(), 1); // 320 -> 1 чанк, осталось 0
        assert_eq!(c.push(&vec![0.0; 100]).len(), 0); // осталось 100
    }

    #[test]
    fn resampler_passes_through_matching_rates() {
        let mut r = Resampler::new(16_000, 16_000);
        assert_eq!(r.process(&[0.25, -0.5, 0.75]), vec![0.25, -0.5, 0.75]);
    }
}

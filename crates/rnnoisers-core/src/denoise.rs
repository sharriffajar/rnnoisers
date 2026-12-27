//! Pure-Rust speech denoising foundation (`af_arnndn` roadmap pillar).
//!
//! Implements a Bark-scale 22-band ERB analysis/synthesis filterbank with:
//! - 480-sample frame hop (10 ms @ 48 kHz) and 960-sample sqrt-Hann COLA window
//! - Zero-padded 1024-point radix-2 FFT with precomputed twiddle factors
//! - Adaptive noise-floor tracking and GRU-style gated VAD state per band
//! - Decision-directed Wiener spectral suppression with configurable floor
//!
//! Zero heap allocations occur inside [`SpeechDenoiser::process_frame`].

use core::f32::consts::PI;

/// Standard RNNoise-compatible frame hop length in samples (10 ms @ 48 kHz).
pub const DENOISE_FRAME_SIZE: usize = 480;
/// Analysis/synthesis window size (2x frame hop for 50% overlap-add).
pub const DENOISE_WINDOW_SIZE: usize = DENOISE_FRAME_SIZE * 2;
/// Power-of-two radix-2 FFT size covering `DENOISE_WINDOW_SIZE`.
pub const DENOISE_FFT_SIZE: usize = 1024;
/// Number of unique complex frequency bins (`N/2 + 1`).
pub const DENOISE_BINS: usize = DENOISE_FFT_SIZE / 2 + 1;
/// Number of perceptual Bark/ERB bands (matches RNNoise band count).
pub const DENOISE_BANDS: usize = 22;

/// RNNoise-inspired Bark band edge frequencies in Hz (23 edges -> 22 bands).
const BARK_EDGES_HZ: [f32; DENOISE_BANDS + 1] = [
    0.0, 200.0, 400.0, 600.0, 800.0, 1_000.0, 1_200.0, 1_400.0, 1_600.0, 2_000.0, 2_400.0,
    2_800.0, 3_200.0, 4_000.0, 4_800.0, 5_600.0, 6_800.0, 8_000.0, 9_600.0, 12_000.0, 15_600.0,
    20_000.0, 24_000.0,
];

/// Configuration for [`SpeechDenoiser`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DenoiserConfig {
    /// Input audio sample rate in Hz.
    pub sample_rate: u32,
    /// Denoising strength in `[0.0, 1.0]`. `0.0` bypasses suppression.
    pub strength: f32,
    /// Maximum attenuation applied to noise-only bands in dB (negative value, e.g. `-24.0`).
    pub floor_db: f32,
    /// Enable temporal smoothing of band gains to suppress musical noise.
    pub smooth_gains: bool,
}

impl Default for DenoiserConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            strength: 0.85,
            floor_db: -24.0,
            smooth_gains: true,
        }
    }
}

/// Telemetry returned for each processed 480-sample frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameStats {
    /// Estimated voice activity probability in `[0.0, 1.0]`.
    pub vad_probability: f32,
    /// Mean linear suppression gain applied across Bark bands.
    pub mean_gain: f32,
    /// Input frame RMS level.
    pub input_rms: f32,
    /// Output frame RMS level.
    pub output_rms: f32,
}

/// Precomputed Bark band bin ranges `[start, end)`.
#[derive(Debug, Clone, Copy)]
struct BandRange {
    start: usize,
    end: usize,
}

/// Allocation-free-per-frame pure-Rust Bark-scale speech denoiser.
#[derive(Debug, Clone)]
pub struct SpeechDenoiser {
    config: DenoiserConfig,
    gain_floor: f32,
    window: [f32; DENOISE_WINDOW_SIZE],
    twiddle_re: [f32; DENOISE_FFT_SIZE / 2],
    twiddle_im: [f32; DENOISE_FFT_SIZE / 2],
    bitrev: [u16; DENOISE_FFT_SIZE],
    bands: [BandRange; DENOISE_BANDS],

    // Overlap-add ring buffers (preallocated, zero heap allocation in process_frame).
    in_buf: [f32; DENOISE_WINDOW_SIZE],
    ola_buf: [f32; DENOISE_WINDOW_SIZE],
    fft_re: [f32; DENOISE_FFT_SIZE],
    fft_im: [f32; DENOISE_FFT_SIZE],
    bin_gain: [f32; DENOISE_BINS],

    // Per-band adaptive state (noise PSD, decision-directed SNR, GRU-style gate state).
    noise_psd: [f32; DENOISE_BANDS],
    prev_energy: [f32; DENOISE_BANDS],
    prev_gain: [f32; DENOISE_BANDS],
    gru_hidden: [f32; DENOISE_BANDS],
    frames_seen: u64,
    last_vad: f32,
}

impl Default for SpeechDenoiser {
    fn default() -> Self {
        Self::new(DenoiserConfig::default())
    }
}

impl SpeechDenoiser {
    /// Creates a new speech denoiser with the supplied configuration.
    pub fn new(config: DenoiserConfig) -> Self {
        let mut window = [0.0_f32; DENOISE_WINDOW_SIZE];
        for (n, w) in window.iter_mut().enumerate() {
            let phase = PI * (n as f32 + 0.5) / (DENOISE_WINDOW_SIZE as f32);
            *w = phase.sin();
        }

        let mut twiddle_re = [0.0_f32; DENOISE_FFT_SIZE / 2];
        let mut twiddle_im = [0.0_f32; DENOISE_FFT_SIZE / 2];
        for k in 0..(DENOISE_FFT_SIZE / 2) {
            let angle = -2.0 * PI * (k as f32) / (DENOISE_FFT_SIZE as f32);
            twiddle_re[k] = angle.cos();
            twiddle_im[k] = angle.sin();
        }

        let log_n = DENOISE_FFT_SIZE.trailing_zeros();
        let mut bitrev = [0_u16; DENOISE_FFT_SIZE];
        for (i, slot) in bitrev.iter_mut().enumerate() {
            *slot = (i.reverse_bits() >> (usize::BITS - log_n)) as u16;
        }

        let mut denoiser = Self {
            config,
            gain_floor: db_to_lin(config.floor_db.clamp(-60.0, 0.0)),
            window,
            twiddle_re,
            twiddle_im,
            bitrev,
            bands: [BandRange { start: 0, end: 1 }; DENOISE_BANDS],
            in_buf: [0.0; DENOISE_WINDOW_SIZE],
            ola_buf: [0.0; DENOISE_WINDOW_SIZE],
            fft_re: [0.0; DENOISE_FFT_SIZE],
            fft_im: [0.0; DENOISE_FFT_SIZE],
            bin_gain: [1.0; DENOISE_BINS],
            noise_psd: [1e-6; DENOISE_BANDS],
            prev_energy: [0.0; DENOISE_BANDS],
            prev_gain: [1.0; DENOISE_BANDS],
            gru_hidden: [0.0; DENOISE_BANDS],
            frames_seen: 0,
            last_vad: 0.0,
        };
        denoiser.rebuild_bands();
        denoiser
    }

    /// Updates denoising strength in `[0.0, 1.0]`.
    pub fn set_strength(&mut self, strength: f32) {
        self.config.strength = strength.clamp(0.0, 1.0);
    }

    /// Returns the current denoising strength.
    #[inline]
    pub fn strength(&self) -> f32 {
        self.config.strength
    }

    /// Updates sample rate and recomputes Bark band bin boundaries.
    pub fn set_sample_rate(&mut self, sample_rate: u32) {
        if sample_rate > 0 && sample_rate != self.config.sample_rate {
            self.config.sample_rate = sample_rate;
            self.rebuild_bands();
            self.reset();
        }
    }

    /// Updates the noise floor in dB (clamped to `[-60.0, 0.0]`).
    pub fn set_floor_db(&mut self, floor_db: f32) {
        let clamped = floor_db.clamp(-60.0, 0.0);
        self.config.floor_db = clamped;
        self.gain_floor = db_to_lin(clamped);
    }

    /// Returns the most recently estimated voice activity probability.
    #[inline]
    pub fn last_vad(&self) -> f32 {
        self.last_vad
    }

    /// Clears all overlap-add and adaptive noise-tracking state.
    pub fn reset(&mut self) {
        self.in_buf.fill(0.0);
        self.ola_buf.fill(0.0);
        self.fft_re.fill(0.0);
        self.fft_im.fill(0.0);
        self.bin_gain.fill(1.0);
        self.noise_psd.fill(1e-6);
        self.prev_energy.fill(0.0);
        self.prev_gain.fill(1.0);
        self.gru_hidden.fill(0.0);
        self.frames_seen = 0;
        self.last_vad = 0.0;
    }

    fn rebuild_bands(&mut self) {
        let sr = self.config.sample_rate.max(8_000) as f32;
        let hz_per_bin = sr / (DENOISE_FFT_SIZE as f32);
        let max_bin = DENOISE_BINS;

        for b in 0..DENOISE_BANDS {
            let f_lo = BARK_EDGES_HZ[b].min(sr * 0.5);
            let f_hi = BARK_EDGES_HZ[b + 1].min(sr * 0.5);
            let start = ((f_lo / hz_per_bin).floor() as usize).min(max_bin.saturating_sub(1));
            let end = ((f_hi / hz_per_bin).ceil() as usize)
                .clamp(start + 1, max_bin);
            self.bands[b] = BandRange { start, end };
        }
    }

    /// Processes a single 480-sample mono frame in-place with zero heap allocations.
    pub fn process_frame(&mut self, frame: &mut [f32; DENOISE_FRAME_SIZE]) -> FrameStats {
        let input_rms = compute_rms(frame);

        // Shift analysis buffer left by one hop and append new frame.
        self.in_buf.copy_within(DENOISE_FRAME_SIZE.., 0);
        self.in_buf[DENOISE_FRAME_SIZE..].copy_from_slice(frame);

        // Apply sqrt-Hann analysis window and zero-pad to FFT size.
        for i in 0..DENOISE_WINDOW_SIZE {
            self.fft_re[i] = self.in_buf[i] * self.window[i];
            self.fft_im[i] = 0.0;
        }
        for i in DENOISE_WINDOW_SIZE..DENOISE_FFT_SIZE {
            self.fft_re[i] = 0.0;
            self.fft_im[i] = 0.0;
        }

        // Forward FFT.
        self.fft_inner::<false>();

        // Compute Bark band energies.
        let mut band_energy = [0.0_f32; DENOISE_BANDS];
        for b in 0..DENOISE_BANDS {
            let range = self.bands[b];
            let mut sum = 0.0_f32;
            for k in range.start..range.end {
                let re = self.fft_re[k];
                let im = self.fft_im[k];
                sum += re * re + im * im;
            }
            band_energy[b] = sum / ((range.end - range.start) as f32);
        }

        // Adaptive noise PSD tracking + GRU-style gated VAD + Wiener gain.
        let mut band_gain = [1.0_f32; DENOISE_BANDS];
        let mut vad_weighted = 0.0_f32;
        let mut total_energy = 1e-12_f32;
        let mut gain_sum = 0.0_f32;
        let strength = self.config.strength;

        for b in 0..DENOISE_BANDS {
            let e = band_energy[b].max(1e-12);
            if self.frames_seen < 6 {
                // Fast initial noise floor bootstrap.
                let alpha = 0.5_f32;
                self.noise_psd[b] = if self.frames_seen == 0 {
                    e
                } else {
                    self.noise_psd[b] * (1.0 - alpha) + e * alpha
                };
            }

            let noise = self.noise_psd[b].max(1e-12);
            let post_snr = (e / noise - 1.0).max(0.0);

            // Compact GRU-style update/reset gate driven by log-SNR ratio.
            let x = (e / noise).ln().clamp(-6.0, 6.0);
            let h_prev = self.gru_hidden[b];
            let z_gate = sigmoid(0.9 * x - 1.1 + 0.6 * h_prev);
            let r_gate = sigmoid(0.5 * x + 0.4 * h_prev);
            let h_cand = (0.8 * x + 0.5 * r_gate * h_prev).tanh();
            let h = (1.0 - z_gate) * h_prev + z_gate * h_cand;
            self.gru_hidden[b] = h;

            let band_vad = sigmoid(1.3 * h + 0.4 * x - 0.6);

            // Update noise floor faster when speech probability is low.
            let noise_rate = if band_vad < 0.35 {
                0.08
            } else if e < noise {
                0.15
            } else {
                0.004
            };
            self.noise_psd[b] = (noise * (1.0 - noise_rate) + e * noise_rate).max(1e-12);

            // Decision-directed a priori SNR (Ephraim-Malah style).
            let prev_g = self.prev_gain[b];
            let prior_snr = (0.88 * prev_g * prev_g * (self.prev_energy[b] / noise)
                + 0.12 * post_snr)
                .max(0.0);

            // Wiener gain with perceptual floor.
            let wiener = prior_snr / (1.0 + prior_snr);
            let raw_gain = (self.gain_floor + (1.0 - self.gain_floor) * wiener).clamp(self.gain_floor, 1.0);
            let blended = 1.0 - strength * (1.0 - raw_gain);
            let g = if self.config.smooth_gains {
                0.65 * self.prev_gain[b] + 0.35 * blended
            } else {
                blended
            };

            band_gain[b] = g;
            self.prev_gain[b] = g;
            self.prev_energy[b] = e;

            vad_weighted += band_vad * e;
            total_energy += e;
            gain_sum += g;
        }

        let vad_prob = (vad_weighted / total_energy).clamp(0.0, 1.0);
        self.last_vad = vad_prob;
        self.frames_seen += 1;

        // Interpolate Bark band gains across FFT bins for smooth spectral envelope.
        self.bin_gain.fill(band_gain[DENOISE_BANDS - 1]);
        for b in 0..DENOISE_BANDS {
            let range = self.bands[b];
            let g = band_gain[b];
            self.bin_gain[range.start..range.end].fill(g);
        }
        // Apply gain to positive and mirrored negative frequency bins.
        for k in 0..DENOISE_BINS {
            let g = self.bin_gain[k];
            self.fft_re[k] *= g;
            self.fft_im[k] *= g;
        }
        for k in 1..(DENOISE_FFT_SIZE / 2) {
            let g = self.bin_gain[k];
            let mirror = DENOISE_FFT_SIZE - k;
            self.fft_re[mirror] *= g;
            self.fft_im[mirror] *= g;
        }

        // Inverse FFT.
        self.fft_inner::<true>();

        // Windowed overlap-add synthesis.
        for i in 0..DENOISE_WINDOW_SIZE {
            self.ola_buf[i] += self.fft_re[i] * self.window[i];
        }

        // Emit first 480 samples and shift overlap buffer left by one hop.
        frame.copy_from_slice(&self.ola_buf[..DENOISE_FRAME_SIZE]);
        self.ola_buf.copy_within(DENOISE_FRAME_SIZE.., 0);
        self.ola_buf[DENOISE_FRAME_SIZE..].fill(0.0);

        let output_rms = compute_rms(frame);
        FrameStats {
            vad_probability: vad_prob,
            mean_gain: gain_sum / (DENOISE_BANDS as f32),
            input_rms,
            output_rms,
        }
    }

    /// Processes an arbitrary-length mono slice in-place in 480-sample chunks.
    /// Any trailing samples shorter than 480 are padded internally without panic.
    pub fn process_buffer(&mut self, samples: &mut [f32]) -> FrameStats {
        let mut last = FrameStats::default();
        let mut offset = 0;
        while offset + DENOISE_FRAME_SIZE <= samples.len() {
            let chunk: &mut [f32; DENOISE_FRAME_SIZE] = (&mut samples[offset..offset + DENOISE_FRAME_SIZE])
                .try_into()
                .unwrap();
            last = self.process_frame(chunk);
            offset += DENOISE_FRAME_SIZE;
        }
        if offset < samples.len() {
            let rem = samples.len() - offset;
            let mut tail = [0.0_f32; DENOISE_FRAME_SIZE];
            tail[..rem].copy_from_slice(&samples[offset..]);
            last = self.process_frame(&mut tail);
            samples[offset..].copy_from_slice(&tail[..rem]);
        }
        last
    }

    /// Iterative in-place Cooley-Tukey radix-2 FFT specialized on direction
    /// with slice-split butterfly loops to eliminate inner-loop branches and bounds checks.
    fn fft_inner<const INVERSE: bool>(&mut self) {
        let n = DENOISE_FFT_SIZE;
        for i in 0..n {
            let j = self.bitrev[i] as usize;
            if i < j {
                self.fft_re.swap(i, j);
                self.fft_im.swap(i, j);
            }
        }

        let tw_re = &self.twiddle_re;
        let tw_im = &self.twiddle_im;
        let mut size = 2;
        while size <= n {
            let half = size / 2;
            let step = n / size;
            for (re_chunk, im_chunk) in self
                .fft_re
                .chunks_exact_mut(size)
                .zip(self.fft_im.chunks_exact_mut(size))
            {
                let (re_even, re_odd) = re_chunk.split_at_mut(half);
                let (im_even, im_odd) = im_chunk.split_at_mut(half);
                let mut tw_idx = 0;
                for k in 0..half {
                    let wr = tw_re[tw_idx];
                    let wi = if INVERSE { -tw_im[tw_idx] } else { tw_im[tw_idx] };
                    tw_idx += step;

                    let er = re_even[k];
                    let ei = im_even[k];
                    let or = re_odd[k];
                    let oi = im_odd[k];

                    let tr = wr * or - wi * oi;
                    let ti = wr * oi + wi * or;

                    re_odd[k] = er - tr;
                    im_odd[k] = ei - ti;
                    re_even[k] = er + tr;
                    im_even[k] = ei + ti;
                }
            }
            size <<= 1;
        }

        if INVERSE {
            let inv_n = 1.0 / (n as f32);
            for (r, im) in self.fft_re.iter_mut().zip(self.fft_im.iter_mut()) {
                *r *= inv_n;
                *im *= inv_n;
            }
        }
    }
}

#[inline]
fn sigmoid(x: f32) -> f32 {
    1.0 / (1.0 + (-x.clamp(-12.0, 12.0)).exp())
}

#[inline]
fn db_to_lin(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

#[inline]
fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    (sum_sq / (samples.len() as f32)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_preserves_signal_cola() {
        let cfg = DenoiserConfig {
            sample_rate: 48_000,
            strength: 0.0,
            floor_db: -24.0,
            smooth_gains: false,
        };
        let mut d = SpeechDenoiser::new(cfg);
        let mut input = vec![0.0_f32; DENOISE_FRAME_SIZE * 8];
        for (i, s) in input.iter_mut().enumerate() {
            *s = (2.0 * PI * 440.0 * (i as f32) / 48_000.0).sin() * 0.5;
        }
        let mut output = input.clone();
        d.process_buffer(&mut output);

        // Compare steady-state frames shifted by the 480-sample overlap-add latency.
        let mut max_err = 0.0_f32;
        for i in (DENOISE_FRAME_SIZE * 2)..(DENOISE_FRAME_SIZE * 7) {
            let err = (output[i] - input[i - DENOISE_FRAME_SIZE]).abs();
            if err > max_err {
                max_err = err;
            }
        }
        assert!(max_err < 1e-4, "COLAs bypass error too high: {max_err}");
    }

    #[test]
    fn reduces_stationary_noise() {
        let mut d = SpeechDenoiser::new(DenoiserConfig {
            sample_rate: 48_000,
            strength: 1.0,
            floor_db: -30.0,
            smooth_gains: true,
        });

        let mut rng: u32 = 0x1234_5678;
        let mut next_noise = || {
            rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((rng >> 8) as f32 / (1u32 << 24) as f32) * 0.2 - 0.1
        };

        let mut in_rms_sum = 0.0_f32;
        let mut out_rms_sum = 0.0_f32;
        for i in 0..40 {
            let mut frame = [0.0_f32; DENOISE_FRAME_SIZE];
            for s in &mut frame {
                *s = next_noise();
            }
            let stats = d.process_frame(&mut frame);
            if i >= 20 {
                in_rms_sum += stats.input_rms;
                out_rms_sum += stats.output_rms;
            }
        }
        assert!(
            out_rms_sum < in_rms_sum * 0.5,
            "expected >6 dB stationary noise reduction: in={in_rms_sum} out={out_rms_sum}"
        );
    }

    #[test]
    fn vad_responds_to_tone_burst() {
        let mut d = SpeechDenoiser::default();
        let mut frame = [0.0_f32; DENOISE_FRAME_SIZE];
        // Prime noise floor with low-level floor.
        for i in 0..10 {
            for (n, s) in frame.iter_mut().enumerate() {
                *s = 0.001 * ((i * DENOISE_FRAME_SIZE + n) as f32 * 0.7).sin();
            }
            d.process_frame(&mut frame);
        }
        // Feed voiced 300 Hz + 900 Hz harmonic speech-like tone.
        let mut peak_vad = 0.0_f32;
        for i in 0..10 {
            for (n, s) in frame.iter_mut().enumerate() {
                let t = ((i * DENOISE_FRAME_SIZE + n) as f32) / 48_000.0;
                *s = 0.4 * (2.0 * PI * 300.0 * t).sin() + 0.25 * (2.0 * PI * 900.0 * t).sin();
            }
            let stats = d.process_frame(&mut frame);
            if stats.vad_probability > peak_vad {
                peak_vad = stats.vad_probability;
            }
        }
        assert!(peak_vad > 0.6, "expected VAD > 0.6 on tone burst, got {peak_vad}");
    }
}

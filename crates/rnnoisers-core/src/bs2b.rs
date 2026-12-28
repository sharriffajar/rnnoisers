//! Pure-Rust Bauer stereophonic-to-binaural crossfeed (`bs2b`).
//!
//! Matches `libbs2b` 3.1.0 coefficient math to IEEE-754 float64 precision.
//! Zero heap allocations occur during audio processing.

use core::f64::consts::PI;

/// Minimum supported sample rate in Hz (matches `BS2B_MINSRATE`).
pub const BS2B_MINSRATE: u32 = 2_000;
/// Maximum supported sample rate in Hz (matches `BS2B_MAXSRATE`).
pub const BS2B_MAXSRATE: u32 = 384_000;
/// Default sample rate in Hz (matches `BS2B_DEFAULT_SRATE`).
pub const BS2B_DEFAULT_SRATE: u32 = 44_100;

/// Minimum low-pass cutoff frequency in Hz (matches `BS2B_MINFCUT`).
pub const BS2B_MINFCUT: i32 = 300;
/// Maximum low-pass cutoff frequency in Hz (matches `BS2B_MAXFCUT`).
pub const BS2B_MAXFCUT: i32 = 2_000;

/// Minimum crossfeed level in 0.1 dB units (matches `BS2B_MINFEED`, 1.0 dB).
pub const BS2B_MINFEED: i32 = 10;
/// Maximum crossfeed level in 0.1 dB units (matches `BS2B_MAXFEED`, 15.0 dB).
pub const BS2B_MAXFEED: i32 = 150;

/// Default packed crossfeed level: 700 Hz cutoff, 4.5 dB feed.
pub const BS2B_DEFAULT_CLEVEL: u32 = 700 | (45 << 16);
/// Chu Moy packed crossfeed level: 700 Hz cutoff, 6.0 dB feed.
pub const BS2B_CMOY_CLEVEL: u32 = 700 | (60 << 16);
/// Jan Meier packed crossfeed level: 650 Hz cutoff, 9.5 dB feed.
pub const BS2B_JMEIER_CLEVEL: u32 = 650 | (95 << 16);

/// Runtime version string matching `libbs2b` 3.1.0.
pub const BS2B_VERSION_STR: &str = "3.1.0";
/// Runtime version integer matching `libbs2b` 3.1.0 (`0x00030100`).
pub const BS2B_VERSION_INT: u32 = 0x0003_0100;

/// Predefined crossfeed presets matching `libbs2b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Default preset (700 Hz, 4.5 dB, 260 us).
    Default,
    /// Chu Moy preset (700 Hz, 6.0 dB, 260 us).
    Cmoy,
    /// Jan Meier preset (650 Hz, 9.5 dB, 280 us).
    JMeier,
    /// Custom `(fcut_hz, feed_tenth_db)` preset.
    Custom { fcut: i32, feed: i32 },
}

impl Level {
    /// Encodes the preset into the packed `libbs2b` 32-bit level format.
    #[inline]
    pub const fn to_raw(self) -> u32 {
        match self {
            Level::Default => BS2B_DEFAULT_CLEVEL,
            Level::Cmoy => BS2B_CMOY_CLEVEL,
            Level::JMeier => BS2B_JMEIER_CLEVEL,
            Level::Custom { fcut, feed } => (fcut as u32 & 0xFFFF) | ((feed as u32) << 16),
        }
    }

    /// Decodes a packed `libbs2b` 32-bit level value.
    #[inline]
    pub const fn from_raw(level: u32) -> Self {
        match level {
            BS2B_DEFAULT_CLEVEL => Level::Default,
            BS2B_CMOY_CLEVEL => Level::Cmoy,
            BS2B_JMEIER_CLEVEL => Level::JMeier,
            other => Level::Custom {
                fcut: (other & 0xFFFF) as i32,
                feed: (other >> 16) as i32,
            },
        }
    }
}

/// Computes the approximate delay in microseconds for a given cutoff frequency.
#[inline]
pub const fn delay_from_fcut(fcut: i32) -> i32 {
    if fcut <= 0 {
        0
    } else {
        (18_700 / fcut) * 10
    }
}

/// Stateful Bauer stereophonic-to-binaural crossfeed processor.
#[derive(Debug, Clone)]
pub struct Bs2b {
    level: u32,
    srate: u32,
    a0_lo: f64,
    b1_lo: f64,
    a0_hi: f64,
    a1_hi: f64,
    b1_hi: f64,
    gain: f64,
    last_lo: [f64; 2],
    last_hi: [f64; 2],
    last_in: [f64; 2],
}

impl Default for Bs2b {
    fn default() -> Self {
        Self::new()
    }
}

impl Bs2b {
    /// Creates a new processor initialized to `Level::Default` at 44,100 Hz.
    pub fn new() -> Self {
        let mut s = Self {
            level: BS2B_DEFAULT_CLEVEL,
            srate: BS2B_DEFAULT_SRATE,
            a0_lo: 0.0,
            b1_lo: 0.0,
            a0_hi: 0.0,
            a1_hi: 0.0,
            b1_hi: 0.0,
            gain: 1.0,
            last_lo: [0.0; 2],
            last_hi: [0.0; 2],
            last_in: [0.0; 2],
        };
        s.init();
        s
    }

    /// Creates a new processor with the given preset and sample rate.
    pub fn with_config(level: Level, srate: u32) -> Self {
        let mut s = Self::new();
        s.set_srate(srate);
        s.set_level(level.to_raw());
        s
    }

    /// Recomputes internal first-order IIR filter coefficients using the exact
    /// `libbs2b` 3.1.0 equations.
    fn init(&mut self) {
        let fcut = self.get_level_fcut() as f64;
        let feed = self.get_level_feed() as f64;
        let sr = self.srate as f64;

        let level_db = feed / 10.0;
        let gb_lo = level_db * -5.0 / 6.0 - 3.0;
        let gb_hi = level_db / 6.0 - 3.0;
        let g_lo = 10.0_f64.powf(gb_lo / 20.0);
        let g_hi = 1.0 - 10.0_f64.powf(gb_hi / 20.0);

        let fc_lo = fcut;
        let fc_hi = fc_lo * 2.0_f64.powf((gb_lo - 20.0 * g_hi.log10()) / 12.0);
        let gain = 1.0 / (1.0 - g_hi + g_lo);

        let x_lo = (-2.0 * PI * fc_lo / sr).exp();
        self.b1_lo = x_lo;
        self.a0_lo = g_lo * (1.0 - x_lo) * gain;

        let x_hi = (-2.0 * PI * fc_hi / sr).exp();
        self.b1_hi = x_hi;
        self.a0_hi = (1.0 - g_hi * (1.0 - x_hi)) * gain;
        self.a1_hi = -x_hi * gain;
        self.gain = gain;
    }

    /// Sets the packed crossfeed level (`fcut | (feed << 16)`).
    /// Out-of-range values are ignored to match `libbs2b`.
    pub fn set_level(&mut self, level: u32) {
        if level == self.level {
            return;
        }
        let fcut = (level & 0xFFFF) as i32;
        let feed = (level >> 16) as i32;
        if !(BS2B_MINFCUT..=BS2B_MAXFCUT).contains(&fcut) {
            return;
        }
        if !(BS2B_MINFEED..=BS2B_MAXFEED).contains(&feed) {
            return;
        }
        self.level = level;
        self.init();
    }

    /// Returns the packed crossfeed level.
    #[inline]
    pub fn get_level(&self) -> u32 {
        self.level
    }

    /// Sets the low-pass cutoff frequency in Hz (`300..=2000`).
    /// Out-of-range values are ignored to match `libbs2b`.
    pub fn set_level_fcut(&mut self, fcut: i32) {
        if !(BS2B_MINFCUT..=BS2B_MAXFCUT).contains(&fcut) {
            return;
        }
        let feed = self.get_level_feed();
        self.set_level((fcut as u32 & 0xFFFF) | ((feed as u32) << 16));
    }

    /// Returns the low-pass cutoff frequency in Hz.
    #[inline]
    pub fn get_level_fcut(&self) -> i32 {
        (self.level & 0xFFFF) as i32
    }

    /// Sets the crossfeed level in 0.1 dB units (`10..=150`).
    /// Out-of-range values are ignored to match `libbs2b`.
    pub fn set_level_feed(&mut self, feed: i32) {
        if !(BS2B_MINFEED..=BS2B_MAXFEED).contains(&feed) {
            return;
        }
        let fcut = self.get_level_fcut();
        self.set_level((fcut as u32 & 0xFFFF) | ((feed as u32) << 16));
    }

    /// Returns the crossfeed level in 0.1 dB units.
    #[inline]
    pub fn get_level_feed(&self) -> i32 {
        (self.level >> 16) as i32
    }

    /// Returns the approximate crossfeed delay in microseconds.
    #[inline]
    pub fn get_level_delay(&self) -> i32 {
        delay_from_fcut(self.get_level_fcut())
    }

    /// Sets the sample rate in Hz (`2000..=384000`).
    /// Out-of-range values are ignored to match `libbs2b`.
    pub fn set_srate(&mut self, srate: u32) {
        if srate == self.srate {
            return;
        }
        if !(BS2B_MINSRATE..=BS2B_MAXSRATE).contains(&srate) {
            return;
        }
        self.srate = srate;
        self.init();
    }

    /// Returns the current sample rate in Hz.
    #[inline]
    pub fn get_srate(&self) -> u32 {
        self.srate
    }

    /// Clears internal filter delay state to zero.
    #[inline]
    pub fn clear(&mut self) {
        self.last_lo = [0.0; 2];
        self.last_hi = [0.0; 2];
        self.last_in = [0.0; 2];
    }

    /// Returns `true` if all internal filter states are zero.
    #[inline]
    pub fn is_clear(&self) -> bool {
        self.last_lo[0] == 0.0
            && self.last_lo[1] == 0.0
            && self.last_hi[0] == 0.0
            && self.last_hi[1] == 0.0
            && self.last_in[0] == 0.0
            && self.last_in[1] == 0.0
    }

    /// Processes a single stereo sample pair in-place in `f64` precision.
    #[inline]
    pub fn process_sample(&mut self, left: f64, right: f64) -> (f64, f64) {
        let lo0 = self.a0_lo * left + self.b1_lo * self.last_lo[0];
        let lo1 = self.a0_lo * right + self.b1_lo * self.last_lo[1];

        let hi0 = self.a0_hi * left + self.a1_hi * self.last_in[0] + self.b1_hi * self.last_hi[0];
        let hi1 = self.a0_hi * right + self.a1_hi * self.last_in[1] + self.b1_hi * self.last_hi[1];

        self.last_lo[0] = lo0;
        self.last_lo[1] = lo1;
        self.last_hi[0] = hi0;
        self.last_hi[1] = hi1;
        self.last_in[0] = left;
        self.last_in[1] = right;

        (hi0 + lo1, hi1 + lo0)
    }

    /// Processes interleaved stereo `f64` samples in-place, clamping outputs to `[-1.0, 1.0]`
    /// to match `libbs2b`.
    pub fn cross_feed_d(&mut self, samples: &mut [f64]) {
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for frame in samples.chunks_exact_mut(2) {
            let l = frame[0];
            let r = frame[1];
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            frame[0] = (hi0 + lo1).clamp(-1.0, 1.0);
            frame[1] = (hi1 + lo0).clamp(-1.0, 1.0);
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }

    /// Processes interleaved stereo `f64` samples stored in big-endian bytes.
    pub fn cross_feed_dbe(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(16) {
            let l_in = f64::from_be_bytes(frame[0..8].try_into().unwrap());
            let r_in = f64::from_be_bytes(frame[8..16].try_into().unwrap());
            let (l_out, r_out) = self.process_sample(l_in, r_in);
            frame[0..8].copy_from_slice(&l_out.clamp(-1.0, 1.0).to_be_bytes());
            frame[8..16].copy_from_slice(&r_out.clamp(-1.0, 1.0).to_be_bytes());
        }
    }

    /// Processes interleaved stereo `f64` samples stored in little-endian bytes.
    pub fn cross_feed_dle(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(16) {
            let l_in = f64::from_le_bytes(frame[0..8].try_into().unwrap());
            let r_in = f64::from_le_bytes(frame[8..16].try_into().unwrap());
            let (l_out, r_out) = self.process_sample(l_in, r_in);
            frame[0..8].copy_from_slice(&l_out.clamp(-1.0, 1.0).to_le_bytes());
            frame[8..16].copy_from_slice(&r_out.clamp(-1.0, 1.0).to_le_bytes());
        }
    }

    /// Processes interleaved stereo `f32` samples in-place, clamping outputs to `[-1.0, 1.0]`
    /// to match `libbs2b`.
    pub fn cross_feed_f(&mut self, samples: &mut [f32]) {
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for frame in samples.chunks_exact_mut(2) {
            let l = frame[0] as f64;
            let r = frame[1] as f64;
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            frame[0] = (hi0 + lo1).clamp(-1.0, 1.0) as f32;
            frame[1] = (hi1 + lo0).clamp(-1.0, 1.0) as f32;
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }

    /// Processes interleaved stereo `f32` samples stored in big-endian bytes.
    pub fn cross_feed_fbe(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(8) {
            let l_in = f32::from_be_bytes(frame[0..4].try_into().unwrap()) as f64;
            let r_in = f32::from_be_bytes(frame[4..8].try_into().unwrap()) as f64;
            let (l_out, r_out) = self.process_sample(l_in, r_in);
            frame[0..4].copy_from_slice(&(l_out.clamp(-1.0, 1.0) as f32).to_be_bytes());
            frame[4..8].copy_from_slice(&(r_out.clamp(-1.0, 1.0) as f32).to_be_bytes());
        }
    }

    /// Processes interleaved stereo `f32` samples stored in little-endian bytes.
    pub fn cross_feed_fle(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(8) {
            let l_in = f32::from_le_bytes(frame[0..4].try_into().unwrap()) as f64;
            let r_in = f32::from_le_bytes(frame[4..8].try_into().unwrap()) as f64;
            let (l_out, r_out) = self.process_sample(l_in, r_in);
            frame[0..4].copy_from_slice(&(l_out.clamp(-1.0, 1.0) as f32).to_le_bytes());
            frame[4..8].copy_from_slice(&(r_out.clamp(-1.0, 1.0) as f32).to_le_bytes());
        }
    }

    /// Processes planar stereo `f64` buffers in-place, clamping outputs to `[-1.0, 1.0]`.
    pub fn cross_feed_planar_f64(&mut self, left: &mut [f64], right: &mut [f64]) {
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for (l_slot, r_slot) in left.iter_mut().zip(right.iter_mut()) {
            let l = *l_slot;
            let r = *r_slot;
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            *l_slot = (hi0 + lo1).clamp(-1.0, 1.0);
            *r_slot = (hi1 + lo0).clamp(-1.0, 1.0);
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }

    /// Processes planar stereo `f32` buffers in-place, clamping outputs to `[-1.0, 1.0]`.
    pub fn cross_feed_planar_f32(&mut self, left: &mut [f32], right: &mut [f32]) {
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for (l_slot, r_slot) in left.iter_mut().zip(right.iter_mut()) {
            let l = *l_slot as f64;
            let r = *r_slot as f64;
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            *l_slot = (hi0 + lo1).clamp(-1.0, 1.0) as f32;
            *r_slot = (hi1 + lo0).clamp(-1.0, 1.0) as f32;
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }

    /// Processes interleaved stereo signed 32-bit PCM samples in-place.
    pub fn cross_feed_s32(&mut self, samples: &mut [i32]) {
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for frame in samples.chunks_exact_mut(2) {
            let l = frame[0] as f64;
            let r = frame[1] as f64;
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            frame[0] = (hi0 + lo1) as i32;
            frame[1] = (hi1 + lo0) as i32;
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }

    /// Processes interleaved stereo unsigned 32-bit PCM samples in-place.
    pub fn cross_feed_u32(&mut self, samples: &mut [u32]) {
        const BIAS: f64 = 2_147_483_648.0;
        for frame in samples.chunks_exact_mut(2) {
            let l_in = frame[0] as f64 - BIAS;
            let r_in = frame[1] as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0] = clamp_u32(l + BIAS);
            frame[1] = clamp_u32(r + BIAS);
        }
    }

    /// Processes interleaved stereo signed 32-bit big-endian bytes in-place.
    pub fn cross_feed_s32be(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(8) {
            let l_in = i32::from_be_bytes(frame[0..4].try_into().unwrap()) as f64;
            let r_in = i32::from_be_bytes(frame[4..8].try_into().unwrap()) as f64;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..4].copy_from_slice(&clamp_i32(l, -2_147_483_648.0, 2_147_483_647.0).to_be_bytes());
            frame[4..8].copy_from_slice(&clamp_i32(r, -2_147_483_648.0, 2_147_483_647.0).to_be_bytes());
        }
    }

    /// Processes interleaved stereo unsigned 32-bit big-endian bytes in-place.
    pub fn cross_feed_u32be(&mut self, bytes: &mut [u8]) {
        const BIAS: f64 = 2_147_483_648.0;
        for frame in bytes.chunks_exact_mut(8) {
            let l_in = u32::from_be_bytes(frame[0..4].try_into().unwrap()) as f64 - BIAS;
            let r_in = u32::from_be_bytes(frame[4..8].try_into().unwrap()) as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..4].copy_from_slice(&clamp_u32(l + BIAS).to_be_bytes());
            frame[4..8].copy_from_slice(&clamp_u32(r + BIAS).to_be_bytes());
        }
    }

    /// Processes interleaved stereo signed 32-bit little-endian bytes in-place.
    pub fn cross_feed_s32le(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(8) {
            let l_in = i32::from_le_bytes(frame[0..4].try_into().unwrap()) as f64;
            let r_in = i32::from_le_bytes(frame[4..8].try_into().unwrap()) as f64;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..4].copy_from_slice(&clamp_i32(l, -2_147_483_648.0, 2_147_483_647.0).to_le_bytes());
            frame[4..8].copy_from_slice(&clamp_i32(r, -2_147_483_648.0, 2_147_483_647.0).to_le_bytes());
        }
    }

    /// Processes interleaved stereo unsigned 32-bit little-endian bytes in-place.
    pub fn cross_feed_u32le(&mut self, bytes: &mut [u8]) {
        const BIAS: f64 = 2_147_483_648.0;
        for frame in bytes.chunks_exact_mut(8) {
            let l_in = u32::from_le_bytes(frame[0..4].try_into().unwrap()) as f64 - BIAS;
            let r_in = u32::from_le_bytes(frame[4..8].try_into().unwrap()) as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..4].copy_from_slice(&clamp_u32(l + BIAS).to_le_bytes());
            frame[4..8].copy_from_slice(&clamp_u32(r + BIAS).to_le_bytes());
        }
    }

    /// Processes interleaved stereo signed 24-bit packed PCM samples (native endian).
    pub fn cross_feed_s24(&mut self, bytes: &mut [u8]) {
        if cfg!(target_endian = "big") {
            self.cross_feed_s24be(bytes);
        } else {
            self.cross_feed_s24le(bytes);
        }
    }

    /// Processes interleaved stereo unsigned 24-bit packed PCM samples (native endian).
    pub fn cross_feed_u24(&mut self, bytes: &mut [u8]) {
        if cfg!(target_endian = "big") {
            self.cross_feed_u24be(bytes);
        } else {
            self.cross_feed_u24le(bytes);
        }
    }

    /// Processes interleaved stereo signed 24-bit big-endian packed PCM samples.
    pub fn cross_feed_s24be(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(6) {
            let l_in = read_s24_be(&frame[0..3]) as f64;
            let r_in = read_s24_be(&frame[3..6]) as f64;
            let (l, r) = self.process_sample(l_in, r_in);
            write_s24_be(&mut frame[0..3], clamp_i32(l, -8_388_608.0, 8_388_607.0));
            write_s24_be(&mut frame[3..6], clamp_i32(r, -8_388_608.0, 8_388_607.0));
        }
    }

    /// Processes interleaved stereo unsigned 24-bit big-endian packed PCM samples.
    pub fn cross_feed_u24be(&mut self, bytes: &mut [u8]) {
        const BIAS: f64 = 8_388_608.0;
        for frame in bytes.chunks_exact_mut(6) {
            let l_in = read_u24_be(&frame[0..3]) as f64 - BIAS;
            let r_in = read_u24_be(&frame[3..6]) as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            write_u24_be(&mut frame[0..3], clamp_u24(l + BIAS));
            write_u24_be(&mut frame[3..6], clamp_u24(r + BIAS));
        }
    }

    /// Processes interleaved stereo signed 24-bit little-endian packed PCM samples.
    pub fn cross_feed_s24le(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(6) {
            let l_in = read_s24_le(&frame[0..3]) as f64;
            let r_in = read_s24_le(&frame[3..6]) as f64;
            let (l, r) = self.process_sample(l_in, r_in);
            write_s24_le(&mut frame[0..3], clamp_i32(l, -8_388_608.0, 8_388_607.0));
            write_s24_le(&mut frame[3..6], clamp_i32(r, -8_388_608.0, 8_388_607.0));
        }
    }

    /// Processes interleaved stereo unsigned 24-bit little-endian packed PCM samples.
    pub fn cross_feed_u24le(&mut self, bytes: &mut [u8]) {
        const BIAS: f64 = 8_388_608.0;
        for frame in bytes.chunks_exact_mut(6) {
            let l_in = read_u24_le(&frame[0..3]) as f64 - BIAS;
            let r_in = read_u24_le(&frame[3..6]) as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            write_u24_le(&mut frame[0..3], clamp_u24(l + BIAS));
            write_u24_le(&mut frame[3..6], clamp_u24(r + BIAS));
        }
    }

    /// Processes interleaved stereo signed 16-bit PCM samples in-place.
    pub fn cross_feed_s16(&mut self, samples: &mut [i16]) {
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for frame in samples.chunks_exact_mut(2) {
            let l = frame[0] as f64;
            let r = frame[1] as f64;
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            frame[0] = (hi0 + lo1) as i16;
            frame[1] = (hi1 + lo0) as i16;
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }

    /// Processes interleaved stereo unsigned 16-bit PCM samples in-place.
    pub fn cross_feed_u16(&mut self, samples: &mut [u16]) {
        const BIAS: f64 = 32_768.0;
        for frame in samples.chunks_exact_mut(2) {
            let l_in = frame[0] as f64 - BIAS;
            let r_in = frame[1] as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0] = clamp_u16(l + BIAS);
            frame[1] = clamp_u16(r + BIAS);
        }
    }

    /// Processes interleaved stereo signed 16-bit big-endian bytes in-place.
    pub fn cross_feed_s16be(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(4) {
            let l_in = i16::from_be_bytes(frame[0..2].try_into().unwrap()) as f64;
            let r_in = i16::from_be_bytes(frame[2..4].try_into().unwrap()) as f64;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..2].copy_from_slice(&(clamp_i32(l, -32_768.0, 32_767.0) as i16).to_be_bytes());
            frame[2..4].copy_from_slice(&(clamp_i32(r, -32_768.0, 32_767.0) as i16).to_be_bytes());
        }
    }

    /// Processes interleaved stereo unsigned 16-bit big-endian bytes in-place.
    pub fn cross_feed_u16be(&mut self, bytes: &mut [u8]) {
        const BIAS: f64 = 32_768.0;
        for frame in bytes.chunks_exact_mut(4) {
            let l_in = u16::from_be_bytes(frame[0..2].try_into().unwrap()) as f64 - BIAS;
            let r_in = u16::from_be_bytes(frame[2..4].try_into().unwrap()) as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..2].copy_from_slice(&clamp_u16(l + BIAS).to_be_bytes());
            frame[2..4].copy_from_slice(&clamp_u16(r + BIAS).to_be_bytes());
        }
    }

    /// Processes interleaved stereo signed 16-bit little-endian bytes in-place.
    pub fn cross_feed_s16le(&mut self, bytes: &mut [u8]) {
        for frame in bytes.chunks_exact_mut(4) {
            let l_in = i16::from_le_bytes(frame[0..2].try_into().unwrap()) as f64;
            let r_in = i16::from_le_bytes(frame[2..4].try_into().unwrap()) as f64;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..2].copy_from_slice(&(clamp_i32(l, -32_768.0, 32_767.0) as i16).to_le_bytes());
            frame[2..4].copy_from_slice(&(clamp_i32(r, -32_768.0, 32_767.0) as i16).to_le_bytes());
        }
    }

    /// Processes interleaved stereo unsigned 16-bit little-endian bytes in-place.
    pub fn cross_feed_u16le(&mut self, bytes: &mut [u8]) {
        const BIAS: f64 = 32_768.0;
        for frame in bytes.chunks_exact_mut(4) {
            let l_in = u16::from_le_bytes(frame[0..2].try_into().unwrap()) as f64 - BIAS;
            let r_in = u16::from_le_bytes(frame[2..4].try_into().unwrap()) as f64 - BIAS;
            let (l, r) = self.process_sample(l_in, r_in);
            frame[0..2].copy_from_slice(&clamp_u16(l + BIAS).to_le_bytes());
            frame[2..4].copy_from_slice(&clamp_u16(r + BIAS).to_le_bytes());
        }
    }

    /// Processes interleaved stereo signed 8-bit PCM samples in-place.
    pub fn cross_feed_s8(&mut self, samples: &mut [i8]) {
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for frame in samples.chunks_exact_mut(2) {
            let l = frame[0] as f64;
            let r = frame[1] as f64;
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            frame[0] = (hi0 + lo1) as i8;
            frame[1] = (hi1 + lo0) as i8;
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }

    /// Processes interleaved stereo unsigned 8-bit PCM samples in-place.
    pub fn cross_feed_u8(&mut self, samples: &mut [u8]) {
        const BIAS: f64 = 128.0;
        let (a0_lo, b1_lo, a0_hi, a1_hi, b1_hi) =
            (self.a0_lo, self.b1_lo, self.a0_hi, self.a1_hi, self.b1_hi);
        let (mut lo0, mut lo1) = (self.last_lo[0], self.last_lo[1]);
        let (mut hi0, mut hi1) = (self.last_hi[0], self.last_hi[1]);
        let (mut in0, mut in1) = (self.last_in[0], self.last_in[1]);

        for frame in samples.chunks_exact_mut(2) {
            let l = frame[0] as f64 - BIAS;
            let r = frame[1] as f64 - BIAS;
            lo0 = a0_lo * l + b1_lo * lo0;
            lo1 = a0_lo * r + b1_lo * lo1;
            hi0 = a0_hi * l + a1_hi * in0 + b1_hi * hi0;
            hi1 = a0_hi * r + a1_hi * in1 + b1_hi * hi1;
            in0 = l;
            in1 = r;
            frame[0] = (hi0 + lo1 + BIAS) as u8;
            frame[1] = (hi1 + lo0 + BIAS) as u8;
        }

        self.last_lo = [lo0, lo1];
        self.last_hi = [hi0, hi1];
        self.last_in = [in0, in1];
    }
}

#[inline]
fn clamp_i32(v: f64, min: f64, max: f64) -> i32 {
    (v as i32).clamp(min as i32, max as i32)
}

#[inline]
fn clamp_u32(v: f64) -> u32 {
    v as u32
}

#[inline]
fn clamp_u24(v: f64) -> u32 {
    (v as u32).min(0x00FF_FFFF)
}

#[inline]
fn clamp_u16(v: f64) -> u16 {
    v as u16
}

#[inline]
fn read_s24_le(b: &[u8]) -> i32 {
    let raw = (b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16);
    if raw & 0x0080_0000 != 0 {
        (raw | 0xFF00_0000) as i32
    } else {
        raw as i32
    }
}

#[inline]
fn read_u24_le(b: &[u8]) -> u32 {
    (b[0] as u32) | ((b[1] as u32) << 8) | ((b[2] as u32) << 16)
}

#[inline]
fn write_s24_le(b: &mut [u8], v: i32) {
    let u = v as u32;
    b[0] = (u & 0xFF) as u8;
    b[1] = ((u >> 8) & 0xFF) as u8;
    b[2] = ((u >> 16) & 0xFF) as u8;
}

#[inline]
fn write_u24_le(b: &mut [u8], v: u32) {
    b[0] = (v & 0xFF) as u8;
    b[1] = ((v >> 8) & 0xFF) as u8;
    b[2] = ((v >> 16) & 0xFF) as u8;
}

#[inline]
fn read_s24_be(b: &[u8]) -> i32 {
    let raw = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | (b[2] as u32);
    if raw & 0x0080_0000 != 0 {
        (raw | 0xFF00_0000) as i32
    } else {
        raw as i32
    }
}

#[inline]
fn read_u24_be(b: &[u8]) -> u32 {
    ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | (b[2] as u32)
}

#[inline]
fn write_s24_be(b: &mut [u8], v: i32) {
    let u = v as u32;
    b[0] = ((u >> 16) & 0xFF) as u8;
    b[1] = ((u >> 8) & 0xFF) as u8;
    b[2] = (u & 0xFF) as u8;
}

#[inline]
fn write_u24_be(b: &mut [u8], v: u32) {
    b[0] = ((v >> 16) & 0xFF) as u8;
    b[1] = ((v >> 8) & 0xFF) as u8;
    b[2] = (v & 0xFF) as u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_presets() {
        let mut b = Bs2b::new();
        assert_eq!(b.get_srate(), 44_100);
        assert_eq!(b.get_level(), BS2B_DEFAULT_CLEVEL);
        assert_eq!(b.get_level_fcut(), 700);
        assert_eq!(b.get_level_feed(), 45);
        assert_eq!(b.get_level_delay(), 260);
        assert!(b.is_clear());

        b.set_level(BS2B_CMOY_CLEVEL);
        assert_eq!(b.get_level_fcut(), 700);
        assert_eq!(b.get_level_feed(), 60);
        assert_eq!(b.get_level_delay(), 260);

        b.set_level(BS2B_JMEIER_CLEVEL);
        assert_eq!(b.get_level_fcut(), 650);
        assert_eq!(b.get_level_feed(), 95);
        assert_eq!(b.get_level_delay(), 280);
    }

    #[test]
    fn bounds_guard() {
        let mut b = Bs2b::new();
        b.set_srate(100);
        assert_eq!(b.get_srate(), 44_100);
        b.set_srate(500_000);
        assert_eq!(b.get_srate(), 44_100);
        b.set_level_fcut(100);
        assert_eq!(b.get_level_fcut(), 700);
        b.set_level_fcut(3000);
        assert_eq!(b.get_level_fcut(), 700);
        b.set_level_feed(5);
        assert_eq!(b.get_level_feed(), 45);
        b.set_level_feed(200);
        assert_eq!(b.get_level_feed(), 45);
    }

    #[test]
    fn clear_and_is_clear() {
        let mut b = Bs2b::new();
        assert!(b.is_clear());
        let mut buf = [1.0_f64, 0.0, 0.0, 0.0, 0.0, 0.0];
        b.cross_feed_d(&mut buf);
        assert!(!b.is_clear());
        b.clear();
        assert!(b.is_clear());
    }

    #[test]
    fn planar_matches_interleaved() {
        let mut a = Bs2b::with_config(Level::Cmoy, 48_000);
        let mut b = Bs2b::with_config(Level::Cmoy, 48_000);
        let mut inter = [0.25_f32, -0.5, 0.75, 0.1, -0.3, 0.6, 0.0, -0.9];
        let mut l = [0.25_f32, 0.75, -0.3, 0.0];
        let mut r = [-0.5_f32, 0.1, 0.6, -0.9];
        a.cross_feed_f(&mut inter);
        b.cross_feed_planar_f32(&mut l, &mut r);
        for i in 0..4 {
            assert_eq!(inter[2 * i], l[i]);
            assert_eq!(inter[2 * i + 1], r[i]);
        }
    }

    #[test]
    fn float_clamps_to_unit_range() {
        let mut b = Bs2b::new();
        let mut d = [1.5_f64, 1.5, -1.5, -1.5];
        b.cross_feed_d(&mut d);
        assert_eq!(d, [1.0, 1.0, -1.0, -1.0]);

        b.clear();
        let mut f = [1.5_f32, 1.5, -1.5, -1.5];
        b.cross_feed_f(&mut f);
        assert_eq!(f, [1.0, 1.0, -1.0, -1.0]);
    }

    #[test]
    fn pcm_formats_round_trip_no_panic() {
        let mut b = Bs2b::new();
        let mut s16 = [1000_i16, -1000, 32767, -32768];
        b.cross_feed_s16(&mut s16);
        let mut u16 = [40000_u16, 20000, 65535, 0];
        b.cross_feed_u16(&mut u16);
        let mut s24 = [0x00, 0x10, 0x00, 0x00, 0xF0, 0xFF];
        b.cross_feed_s24le(&mut s24);
        b.cross_feed_s24be(&mut s24);
        let mut s32 = [1_000_000_i32, -1_000_000];
        b.cross_feed_s32(&mut s32);
        let mut u8b = [200_u8, 50, 255, 0];
        b.cross_feed_u8(&mut u8b);
        let mut s8b = [100_i8, -100, 127, -128];
        b.cross_feed_s8(&mut s8b);
    }
}

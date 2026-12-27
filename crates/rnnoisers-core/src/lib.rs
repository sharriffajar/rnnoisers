//! Core pure-Rust engine for `rnnoisers`.
//! Targets FFmpeg surface: `libavfilter/af_arnndn.c, libbs2b.so.0, af_ladspa.c, af_lv2.c`.

#![forbid(unsafe_code)]

pub mod bs2b;
pub mod denoise;

pub use bs2b::{
    Bs2b, Level, BS2B_CMOY_CLEVEL, BS2B_DEFAULT_CLEVEL, BS2B_DEFAULT_SRATE, BS2B_JMEIER_CLEVEL,
    BS2B_MAXFCUT, BS2B_MAXFEED, BS2B_MAXSRATE, BS2B_MINFCUT, BS2B_MINFEED, BS2B_MINSRATE,
    BS2B_VERSION_INT, BS2B_VERSION_STR,
};
pub use denoise::{
    DenoiserConfig, FrameStats, SpeechDenoiser, DENOISE_BANDS, DENOISE_BINS, DENOISE_FFT_SIZE,
    DENOISE_FRAME_SIZE, DENOISE_WINDOW_SIZE,
};

/// Crate version string.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// FFmpeg rewrite map node ID.
pub const MAP_ID: &str = "flt-audio-restore";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_present() {
        assert!(!VERSION.is_empty());
        assert_eq!(MAP_ID, "flt-audio-restore");
    }
}

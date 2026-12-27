//! Core pure-Rust engine for `rnnoisers`.
//! Targets FFmpeg surface: `libavfilter/af_arnndn.c, libbs2b.so.0, af_ladspa.c, af_lv2.c`.

#![forbid(unsafe_code)]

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

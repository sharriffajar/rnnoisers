# Design: rnnoisers

## 1. Objective

Pure-Rust audio restoration toolkit covering RNNoise-style GRU speech denoising (af_arnndn) and drop-in libbs2b.so.0 Bauer stereophonic-to-binaural crossfeed.

Target surface: `libavfilter/af_arnndn.c, libbs2b.so.0, af_ladspa.c, af_lv2.c` (FFmpeg map node `flt-audio-restore`).

## 2. What It Eliminates

C libbs2b.so.0 runtime dependency and external model/plugin glue boilerplate.

## 3. Architecture

4-crate workspace matching NVM Lab drop-in conventions:

1. `rnnoisers-core`: pure-Rust engine with `#![forbid(unsafe_code)]`.
2. `rnnoisers`: idiomatic safe Rust facade crate.
3. `rnnoisers-capi`: quarantined C ABI layer exporting locked `libbs2b.so.0` symbols with `catch_unwind`.
4. `rnnoisers-diff-test`: differential parity & throughput benchmark runner against system reference binaries/libraries.

## 4. Verification Criteria

- Unit tests green across all crates.
- Zero `unsafe` outside `rnnoisers-capi`.
- Differential parity verified against system FFmpeg / C library.
- Clean `DT_NEEDED` without unnecessary C++ or OpenMP runtime libraries.

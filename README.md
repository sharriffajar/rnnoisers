# rnnoisers

**Pure-Rust Audio Restoration & Drop-In libbs2b.so.0 / RNNoise**

Pure-Rust audio restoration toolkit covering RNNoise-style GRU speech denoising (af_arnndn) and drop-in libbs2b.so.0 Bauer stereophonic-to-binaural crossfeed.

- **FFmpeg Map Target:** `flt-audio-restore` (`libavfilter/af_arnndn.c, libbs2b.so.0, af_ladspa.c, af_lv2.c`)
- **Target SONAME:** `libbs2b.so.0`
- **Design Doc:** [docs/designs/rnnoisers_pure_rust_engine.md](docs/designs/rnnoisers_pure_rust_engine.md)
- **Roadmap:** [docs/ROADMAP.md](docs/ROADMAP.md)
- **Locked ABI Symbols:** [docs/abi_symbols_lock.txt](docs/abi_symbols_lock.txt)
- **License:** Dual-licensed under MIT or Apache-2.0.

## Workspace Structure

- **`crates/rnnoisers`**: Public facade crate (`#![forbid(unsafe_code)]`).
- **`crates/rnnoisers-core`**: Pure-Rust core engine (`#![forbid(unsafe_code)]`).
- **`crates/rnnoisers-capi`**: C ABI layer (`cdylib` + `rlib`, target SONAME `libbs2b.so.0`). All `unsafe` code is isolated here with `catch_unwind` and null-pointer guards.
- **`crates/rnnoisers-diff-test`**: Dev-only differential parity and benchmark harness.

## Quick Check

```bash
cargo test --workspace
```

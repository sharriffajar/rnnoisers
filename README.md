# rnnoisers

**Pure-Rust Audio Restoration & Drop-In libbs2b.so.0 / RNNoise Foundation**

Pure-Rust audio restoration toolkit covering Bauer stereophonic-to-binaural crossfeed (`libbs2b.so.0` drop-in for FFmpeg `-af bs2b`) and an allocation-free-per-frame Bark-scale speech denoising foundation (`af_arnndn` roadmap pillar).

- **FFmpeg Map Target:** `flt-audio-restore` (`libavfilter/af_arnndn.c, libbs2b.so.0, af_ladspa.c, af_lv2.c`)
- **Target SONAME:** `libbs2b.so.0` (41/41 locked `bs2b_*` symbols)
- **Design Doc:** [docs/designs/rnnoisers_pure_rust_engine.md](docs/designs/rnnoisers_pure_rust_engine.md)
- **Roadmap:** [docs/ROADMAP.md](docs/ROADMAP.md)
- **Locked ABI Symbols:** [docs/abi_symbols_lock.txt](docs/abi_symbols_lock.txt)
- **License:** Dual-licensed under MIT or Apache-2.0.

## Workspace Structure

- **`crates/rnnoisers`**: Public safe Rust facade (`#![forbid(unsafe_code)]`).
- **`crates/rnnoisers-core`**: Zero-dependency pure-Rust engine (`#![forbid(unsafe_code)]`) containing `bs2b` crossfeed and `denoise` Bark-scale Wiener/GRU-gated speech denoiser.
- **`crates/rnnoisers-capi`**: Quarantined C ABI layer (`cdylib` + `rlib`, SONAME `libbs2b.so.0`, outputs `libbs2b.so`). All `unsafe` isolated here with `catch_unwind` and null-pointer guards.
- **`crates/rnnoisers-diff-test`**: Dev-only differential parity & throughput harness comparing directly against `/lib/x86_64-linux-gnu/libbs2b.so.0` via `dlopen`.
- **`crates/rnnoisers-web`**: Zero-dependency `wasm32-unknown-unknown` playground module (`web/rnnoisers_web.wasm`, 81 KB).

## Verified Parity & Benchmarks

Tested against system `/lib/x86_64-linux-gnu/libbs2b.so.0` (version `3.1.0`, `0x00030100`):

- **f64 differential parity** across `default`, `cmoy`, `jmeier`, `custom(500,80)` at `8000` to `192000` Hz: **294.51 to 315.86 dB SNR**, worst max abs error **`1.665e-15`**.
- **Multi-format parity** (`default @ 44100 Hz`):
  - `f32`: **inf dB SNR** (`0.000e0` max error)
  - `s32`: **0 LSB** max diff
  - `s16`: **0 LSB** max diff
  - `u8`: **1 LSB** max diff
- **Throughput** (10s stereo `f32` @ 44.1 kHz):
  - `libbs2b` C: `5.077 ms` (`1969.8x` realtime)
  - `rnnoisers` Rust: `1.860 ms` (`5375.3x` realtime, **2.73x faster**)
- **Live FFmpeg `LD_PRELOAD` smoke test** (`-af bs2b=profile=cmoy`): **bit-exact SHA-256 match** (`ca0ab2f8ea86fbcfb9d5eea5299ac92893f06e0415df45d38e9ff0ce6d45ddd6`).
- **Clean `DT_NEEDED`**: `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`, `ld-linux-x86-64.so.2`.

## Quick Check

```bash
cargo test --workspace
cargo build --release -p rnnoisers-capi
ln -sf libbs2b.so target/release/libbs2b.so.0
cargo run --release -p rnnoisers-diff-test
```

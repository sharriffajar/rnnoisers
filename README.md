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
  - `libbs2b` C: `5.382 ms` (`1858.1x` realtime)
  - `rnnoisers` Rust (with unit-range clamping matching `libbs2b`): `2.390 ms` (`4183.9x` realtime, **2.25x faster**)
- **Real-world corpus FFmpeg `LD_PRELOAD` matrix** (`./scripts/run_corpus_test.sh`, 12/12 bit-exact SHA-256 matches):
  - `speech_44k_stereo.wav` (44.1 kHz, 2ch, 5.0s): `default`, `cmoy`, `jmeier` bit-exact
  - `demo_mixed_44k.wav` (44.1 kHz, 2ch, 5.0s): `default`, `cmoy`, `jmeier` bit-exact
  - `car-horn.wav` (48 kHz, 1ch, 5.89s): `default`, `cmoy`, `jmeier` bit-exact
  - `test.mp3` (44.1 kHz, 1ch, 10.03s, hot peaks > 0 dBFS): `default`, `cmoy`, `jmeier` bit-exact (fixed missing `[-1.0, 1.0]` clamp caught by this file)
- **Real-speech Bark/ERB denoiser benchmark** (`speech_44k_stereo.wav` decoded to 48 kHz mono + white noise):
  - 0 dB input SNR -> **7.57 dB** (`+7.58 dB`), `26.37 ms` (`189.6x` RT)
  - 5 dB input SNR -> **10.45 dB** (`+5.46 dB`), `25.49 ms` (`196.2x` RT)
  - 10 dB input SNR -> **12.16 dB** (`+2.16 dB`), `26.50 ms` (`188.7x` RT)
- **Clean `DT_NEEDED`**: `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`, `ld-linux-x86-64.so.2`.

## Quick Check

```bash
cargo test --workspace
cargo build --release -p rnnoisers-capi
ln -sf libbs2b.so target/release/libbs2b.so.0
cargo run --release -p rnnoisers-diff-test
```

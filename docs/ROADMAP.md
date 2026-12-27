# rnnoisers Roadmap

Target FFmpeg node: `flt-audio-restore` (`libavfilter/af_arnndn.c, libbs2b.so.0, af_ladspa.c, af_lv2.c`).
Goal: Replace C `libbs2b.so.0` runtime dependency and provide a zero-dependency pure-Rust speech denoising foundation.

## Phases

- [x] **Phase 0:** Zero-dep Bauer stereophonic-to-binaural crossfeed (`libbs2b.so.0` 1:1 parity, 294.51 to 315.86 dB f64 SNR, bit-exact f32/s16/s32)
- [x] **Phase 1:** Bark-scale 22-band ERB filterbank + Wiener/GRU-gated pure-Rust speech denoiser foundation (`af_arnndn` pillar)
- [x] **Phase 2:** Real-time overlap-add framing with zero heap allocations in process loop
- [x] **Phase 3:** Locked `libbs2b.so.0` C ABI drop-in (41/41 symbols, 12/12 real-corpus FFmpeg `LD_PRELOAD` bit-exact SHA-256, `[-1.0, 1.0]` float clamping parity, real-speech denoiser `+7.58 dB` @ 0 dB SNR at `~190x` RT) + WASM browser playground (`web/rnnoisers_web.wasm`, 81 KB)
- [ ] **Release v0.1.0:** Publish showcase page on `nvm.web.id/rnnoisers/` and tag release.

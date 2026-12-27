# rnnoisers Roadmap

Target FFmpeg node: `flt-audio-restore` (`libavfilter/af_arnndn.c, libbs2b.so.0, af_ladspa.c, af_lv2.c`).
Goal: C libbs2b.so.0 runtime dependency and external model/plugin glue boilerplate.

## Phases

- [ ] **Phase 0:** Zero-dep Bauer stereophonic-to-binaural crossfeed (libbs2b.so.0 1:1 parity)
- [ ] **Phase 1:** Bark-scale ERB filterbank + compact pure-Rust GRU speech denoiser (af_arnndn)
- [ ] **Phase 2:** Real-time ring-buffer framing with zero allocations in process loop
- [ ] **Phase 3:** Locked libbs2b.so.0 C ABI drop-in + WASM live mic/file demo
- [ ] **Release v0.1.0:** Differential parity green, WASM studio demo built, showcase page published on `nvm.web.id/rnnoisers/`.

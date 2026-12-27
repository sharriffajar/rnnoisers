"use strict";

const SAMPLE_RATE = 48000;
let wasm = null;
let audioCtx = null;
let currentNode = null;

let rawLeft = null;
let rawRight = null;
let rawSampleRate = SAMPLE_RATE;
let procLeft = null;
let procRight = null;

const el = (id) => document.getElementById(id);

function ensureAudioCtx() {
  if (!audioCtx) {
    const AC = window.AudioContext || window.webkitAudioContext;
    audioCtx = new AC();
  }
  if (audioCtx.state === "suspended") {
    audioCtx.resume();
  }
  return audioCtx;
}

function generateSpeechWithNoise() {
  const sr = SAMPLE_RATE;
  const dur = 3.0;
  const n = Math.floor(sr * dur);
  const l = new Float32Array(n);
  const r = new Float32Array(n);
  let seed = 0x13579bdf;
  const rand = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296 - 0.5;
  };
  for (let i = 0; i < n; i++) {
    const t = i / sr;
    const env =
      (t > 0.4 && t < 1.3 ? Math.sin(Math.PI * ((t - 0.4) / 0.9)) : 0) +
      (t > 1.6 && t < 2.6 ? Math.sin(Math.PI * ((t - 1.6) / 1.0)) : 0);
    const f0 = 155 + 18 * Math.sin(2 * Math.PI * 3.0 * t);
    const voice =
      env *
      (0.35 * Math.sin(2 * Math.PI * f0 * t) +
        0.22 * Math.sin(2 * Math.PI * 2 * f0 * t) +
        0.14 * Math.sin(2 * Math.PI * 3 * f0 * t) +
        0.08 * Math.sin(2 * Math.PI * 5 * f0 * t));
    const noise = rand() * 0.16;
    l[i] = voice * 0.9 + noise;
    r[i] = voice * 0.45 + noise * 0.9;
  }
  rawLeft = l;
  rawRight = r;
  rawSampleRate = sr;
  el("source-meta").textContent = "Source: Synthetic speech-like harmonics + broadband hiss (48 kHz stereo)";
  processAndRender();
}

function generateHardPannedStereo() {
  const sr = SAMPLE_RATE;
  const dur = 3.0;
  const n = Math.floor(sr * dur);
  const l = new Float32Array(n);
  const r = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    const t = i / sr;
    const beat = (t * 2) % 1;
    const envL = Math.exp(-beat * 6);
    const envR = Math.exp(-(((t * 2 + 0.5) % 1) * 6));
    l[i] = envL * (0.4 * Math.sin(2 * Math.PI * 261.63 * t) + 0.25 * Math.sin(2 * Math.PI * 523.25 * t));
    r[i] = envR * (0.35 * Math.sin(2 * Math.PI * 392.0 * t) + 0.2 * Math.sin(2 * Math.PI * 783.99 * t));
  }
  rawLeft = l;
  rawRight = r;
  rawSampleRate = sr;
  el("source-meta").textContent = "Source: Hard-panned stereo plucks (48 kHz, ideal for bs2b crossfeed)";
  processAndRender();
}

function processAndRender() {
  if (!wasm || !rawLeft || !rawRight) return;
  const n = rawLeft.length;
  const t0 = performance.now();

  const ptrL = wasm.wasm_alloc_f32(n);
  const ptrR = wasm.wasm_alloc_f32(n);
  let heap = new Float32Array(wasm.memory.buffer);
  heap.set(rawLeft, ptrL >>> 2);
  heap.set(rawRight, ptrR >>> 2);

  let peakVad = 0;

  if (el("denoise-enabled").checked) {
    const d = wasm.wasm_denoise_create(rawSampleRate);
    wasm.wasm_denoise_set_strength(d, Number(el("denoise-strength").value) / 100);
    wasm.wasm_denoise_set_floor_db(d, Number(el("denoise-floor").value));
    const vL = wasm.wasm_denoise_process_mono(d, ptrL, n);
    wasm.wasm_denoise_reset(d);
    const vR = wasm.wasm_denoise_process_mono(d, ptrR, n);
    peakVad = Math.max(vL, vR);
    wasm.wasm_denoise_destroy(d);
  }

  const preset = Number(el("bs2b-preset").value);
  if (preset !== 0) {
    const b = wasm.wasm_bs2b_create(rawSampleRate);
    if (preset >= 1 && preset <= 3) {
      wasm.wasm_bs2b_set_preset(b, preset);
    } else {
      wasm.wasm_bs2b_set_params(b, Number(el("bs2b-fcut").value), Number(el("bs2b-feed").value));
    }
    wasm.wasm_bs2b_process_planar(b, ptrL, ptrR, n);
    wasm.wasm_bs2b_destroy(b);
  }

  heap = new Float32Array(wasm.memory.buffer);
  procLeft = heap.slice(ptrL >>> 2, (ptrL >>> 2) + n);
  procRight = heap.slice(ptrR >>> 2, (ptrR >>> 2) + n);
  wasm.wasm_free_f32(ptrL, n);
  wasm.wasm_free_f32(ptrR, n);

  const elapsed = performance.now() - t0;
  el("stat-vad").textContent = el("denoise-enabled").checked ? peakVad.toFixed(2) : "off";
  el("stat-time").textContent = `${elapsed.toFixed(2)} ms`;
  drawWaveform();
}

function drawWaveform() {
  const canvas = el("wave-canvas");
  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.clearRect(0, 0, w, h);

  ctx.strokeStyle = "#1c202c";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(0, h / 2);
  ctx.lineTo(w, h / 2);
  ctx.stroke();

  if (!rawLeft || !procLeft) return;
  const n = rawLeft.length;
  const step = Math.max(1, Math.floor(n / w));

  const plot = (data, color) => {
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.25;
    ctx.beginPath();
    for (let x = 0; x < w; x++) {
      const start = Math.floor((x / w) * n);
      let peak = 0;
      for (let i = 0; i < step && start + i < n; i++) {
        const v = Math.abs(data[start + i]);
        if (v > peak) peak = v;
      }
      const amp = Math.min(1, peak) * (h * 0.44);
      ctx.moveTo(x, h / 2 - amp);
      ctx.lineTo(x, h / 2 + amp);
    }
    ctx.stroke();
  };

  plot(rawLeft, "rgba(100, 116, 139, 0.55)");
  plot(procLeft, "rgba(52, 211, 153, 0.85)");
}

function stopPlayback() {
  if (currentNode) {
    try {
      currentNode.stop();
    } catch (_) {}
    currentNode.disconnect();
    currentNode = null;
  }
}

function playBuffers(left, right) {
  if (!left || !right) return;
  stopPlayback();
  const ctx = ensureAudioCtx();
  const buf = ctx.createBuffer(2, left.length, rawSampleRate);
  buf.getChannelData(0).set(left);
  buf.getChannelData(1).set(right);
  const src = ctx.createBufferSource();
  src.buffer = buf;
  src.connect(ctx.destination);
  src.start();
  currentNode = src;
}

function bindEvents() {
  el("btn-gen-speech").addEventListener("click", () => {
    el("btn-gen-speech").classList.add("active");
    el("btn-gen-stereo").classList.remove("active");
    generateSpeechWithNoise();
  });

  el("btn-gen-stereo").addEventListener("click", () => {
    el("btn-gen-stereo").classList.add("active");
    el("btn-gen-speech").classList.remove("active");
    generateHardPannedStereo();
  });

  el("file-input").addEventListener("change", async (ev) => {
    const file = ev.target.files?.[0];
    if (!file) return;
    const ctx = ensureAudioCtx();
    const arr = await file.arrayBuffer();
    const decoded = await ctx.decodeAudioData(arr);
    rawSampleRate = decoded.sampleRate;
    rawLeft = new Float32Array(decoded.getChannelData(0));
    rawRight = new Float32Array(decoded.numberOfChannels > 1 ? decoded.getChannelData(1) : decoded.getChannelData(0));
    el("btn-gen-speech").classList.remove("active");
    el("btn-gen-stereo").classList.remove("active");
    el("source-meta").textContent = `Source: ${file.name} (${rawSampleRate} Hz, ${decoded.duration.toFixed(2)}s)`;
    processAndRender();
  });

  el("bs2b-preset").addEventListener("change", () => {
    const p = Number(el("bs2b-preset").value);
    if (p === 1) {
      el("bs2b-fcut").value = 700;
      el("bs2b-feed").value = 45;
    } else if (p === 2) {
      el("bs2b-fcut").value = 700;
      el("bs2b-feed").value = 60;
    } else if (p === 3) {
      el("bs2b-fcut").value = 650;
      el("bs2b-feed").value = 95;
    }
    el("val-fcut").textContent = `${el("bs2b-fcut").value} Hz`;
    el("val-feed").textContent = `${(Number(el("bs2b-feed").value) / 10).toFixed(1)} dB`;
    processAndRender();
  });

  const onCustomParam = () => {
    el("bs2b-preset").value = "4";
    el("val-fcut").textContent = `${el("bs2b-fcut").value} Hz`;
    el("val-feed").textContent = `${(Number(el("bs2b-feed").value) / 10).toFixed(1)} dB`;
    processAndRender();
  };
  el("bs2b-fcut").addEventListener("input", onCustomParam);
  el("bs2b-feed").addEventListener("input", onCustomParam);

  el("denoise-enabled").addEventListener("change", processAndRender);
  el("denoise-strength").addEventListener("input", () => {
    el("val-strength").textContent = `${el("denoise-strength").value}%`;
    processAndRender();
  });
  el("denoise-floor").addEventListener("input", () => {
    el("val-floor").textContent = `${el("denoise-floor").value} dB`;
    processAndRender();
  });

  el("btn-play").addEventListener("click", () => playBuffers(procLeft, procRight));
  el("btn-play-raw").addEventListener("click", () => playBuffers(rawLeft, rawRight));
  el("btn-stop").addEventListener("click", stopPlayback);
}

async function init() {
  bindEvents();
  try {
    const resp = await fetch("rnnoisers_web.wasm");
    const bytes = await resp.arrayBuffer();
    const { instance } = await WebAssembly.instantiate(bytes, {});
    wasm = instance.exports;
    el("wasm-status").textContent = `WASM ready (${(bytes.byteLength / 1024).toFixed(1)} KB)`;
    el("wasm-status").classList.add("ok");
    generateSpeechWithNoise();
  } catch (err) {
    el("wasm-status").textContent = `WASM error: ${err}`;
  }
}

init();

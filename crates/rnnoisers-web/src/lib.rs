//! Zero-dependency WASM bindings for `rnnoisers` (`wasm32-unknown-unknown`).
//!
//! Exposes both `bs2b` Bauer crossfeed and `SpeechDenoiser` for live browser playback.

#![allow(clippy::missing_safety_doc)]

use std::slice;

use rnnoisers_core::{
    Bs2b, DenoiserConfig, SpeechDenoiser, BS2B_CMOY_CLEVEL, BS2B_DEFAULT_CLEVEL, BS2B_JMEIER_CLEVEL,
};

#[no_mangle]
pub extern "C" fn wasm_alloc_f32(len: usize) -> *mut f32 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let mut buf = vec![0.0_f32; len].into_boxed_slice();
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr
}

#[no_mangle]
pub unsafe extern "C" fn wasm_free_f32(ptr: *mut f32, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let slice_ptr = std::ptr::slice_from_raw_parts_mut(ptr, len);
    let _ = Box::from_raw(slice_ptr);
}

#[no_mangle]
pub extern "C" fn wasm_bs2b_create(srate: u32) -> *mut Bs2b {
    let mut b = Bs2b::new();
    b.set_srate(srate);
    Box::into_raw(Box::new(b))
}

#[no_mangle]
pub unsafe extern "C" fn wasm_bs2b_destroy(ptr: *mut Bs2b) {
    if !ptr.is_null() {
        let _ = Box::from_raw(ptr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn wasm_bs2b_set_preset(ptr: *mut Bs2b, preset: u32) {
    if ptr.is_null() {
        return;
    }
    let level = match preset {
        1 => BS2B_DEFAULT_CLEVEL,
        2 => BS2B_CMOY_CLEVEL,
        3 => BS2B_JMEIER_CLEVEL,
        _ => return,
    };
    (*ptr).set_level(level);
}

#[no_mangle]
pub unsafe extern "C" fn wasm_bs2b_set_params(ptr: *mut Bs2b, fcut: i32, feed: i32) {
    if ptr.is_null() {
        return;
    }
    let b = &mut *ptr;
    b.set_level_fcut(fcut);
    b.set_level_feed(feed);
}

#[no_mangle]
pub unsafe extern "C" fn wasm_bs2b_process_planar(
    ptr: *mut Bs2b,
    left_ptr: *mut f32,
    right_ptr: *mut f32,
    frames: usize,
) {
    if ptr.is_null() || left_ptr.is_null() || right_ptr.is_null() || frames == 0 {
        return;
    }
    let left = slice::from_raw_parts_mut(left_ptr, frames);
    let right = slice::from_raw_parts_mut(right_ptr, frames);
    (*ptr).cross_feed_planar_f32(left, right);
}

#[no_mangle]
pub unsafe extern "C" fn wasm_bs2b_clear(ptr: *mut Bs2b) {
    if !ptr.is_null() {
        (*ptr).clear();
    }
}

#[no_mangle]
pub extern "C" fn wasm_denoise_create(srate: u32) -> *mut SpeechDenoiser {
    let cfg = DenoiserConfig {
        sample_rate: srate,
        ..DenoiserConfig::default()
    };
    Box::into_raw(Box::new(SpeechDenoiser::new(cfg)))
}

#[no_mangle]
pub unsafe extern "C" fn wasm_denoise_destroy(ptr: *mut SpeechDenoiser) {
    if !ptr.is_null() {
        let _ = Box::from_raw(ptr);
    }
}

#[no_mangle]
pub unsafe extern "C" fn wasm_denoise_set_strength(ptr: *mut SpeechDenoiser, strength: f32) {
    if !ptr.is_null() {
        (*ptr).set_strength(strength);
    }
}

#[no_mangle]
pub unsafe extern "C" fn wasm_denoise_set_floor_db(ptr: *mut SpeechDenoiser, floor_db: f32) {
    if !ptr.is_null() {
        (*ptr).set_floor_db(floor_db);
    }
}

#[no_mangle]
pub unsafe extern "C" fn wasm_denoise_reset(ptr: *mut SpeechDenoiser) {
    if !ptr.is_null() {
        (*ptr).reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn wasm_denoise_process_mono(
    ptr: *mut SpeechDenoiser,
    buf_ptr: *mut f32,
    len: usize,
) -> f32 {
    if ptr.is_null() || buf_ptr.is_null() || len == 0 {
        return 0.0;
    }
    let buf = slice::from_raw_parts_mut(buf_ptr, len);
    (*ptr).process_buffer(buf).vad_probability
}

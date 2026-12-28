//! Quarantined C ABI layer for `rnnoisers` (target SONAME `libbs2b.so.0`).
//!
//! Exports all 41 locked `bs2b_*` symbols from `docs/abi_symbols_lock.txt`.
//! Every entry point uses `std::panic::catch_unwind` and null-pointer guards.

#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, c_int, c_uint, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::slice;

use rnnoisers_core::{Bs2b, BS2B_VERSION_INT, BS2B_VERSION_STR};

static VERSION_C: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();
static BS2B_VERSION_C: &[u8] = b"3.1.0\0";

/// Opaque C handle matching `libbs2b`'s `t_bs2bdp` pointer target.
///
/// The first fields mirror `libbs2b`'s `struct t_bs2bd` layout (`level`, `srate`),
/// followed by the safe pure-Rust processor instance.
#[repr(C)]
pub struct t_bs2bd {
    pub level: u32,
    pub srate: u32,
    inner: Bs2b,
}

/// C ABI pointer type matching `libbs2b`.
#[allow(non_camel_case_types)]
pub type t_bs2bdp = *mut t_bs2bd;

/// Returns the `rnnoisers` crate version as a null-terminated C string.
#[no_mangle]
pub extern "C" fn rnnoisers_version() -> *const c_char {
    VERSION_C.as_ptr().cast()
}

/// Returns the `libbs2b` runtime version string (`"3.1.0"`).
#[no_mangle]
pub extern "C" fn bs2b_runtime_version() -> *const c_char {
    let _ = BS2B_VERSION_STR;
    BS2B_VERSION_C.as_ptr().cast()
}

/// Returns the `libbs2b` runtime version integer (`0x00030100`).
#[no_mangle]
pub extern "C" fn bs2b_runtime_version_int() -> c_uint {
    BS2B_VERSION_INT
}

/// Allocates and initializes a new `bs2b` processor handle.
#[no_mangle]
pub extern "C" fn bs2b_open() -> t_bs2bdp {
    catch_unwind(|| {
        let inner = Bs2b::new();
        let boxed = Box::new(t_bs2bd {
            level: inner.get_level(),
            srate: inner.get_srate(),
            inner,
        });
        Box::into_raw(boxed)
    })
    .unwrap_or(ptr::null_mut())
}

/// Closes and frees a `bs2b` processor handle. Safe on null pointers.
///
/// # Safety
/// `bs2bdp` must be null or a valid pointer previously returned by [`bs2b_open`].
#[no_mangle]
pub unsafe extern "C" fn bs2b_close(bs2bdp: t_bs2bdp) {
    if bs2bdp.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let _ = Box::from_raw(bs2bdp);
    }));
}

#[inline]
unsafe fn with_bs2b_mut<R>(bs2bdp: t_bs2bdp, default: R, f: impl FnOnce(&mut t_bs2bd) -> R) -> R {
    if bs2bdp.is_null() {
        return default;
    }
    catch_unwind(AssertUnwindSafe(|| {
        let state = &mut *bs2bdp;
        let out = f(state);
        state.level = state.inner.get_level();
        state.srate = state.inner.get_srate();
        out
    }))
    .unwrap_or(default)
}

#[inline]
unsafe fn with_bs2b_ref<R>(bs2bdp: t_bs2bdp, default: R, f: impl FnOnce(&t_bs2bd) -> R) -> R {
    if bs2bdp.is_null() {
        return default;
    }
    catch_unwind(AssertUnwindSafe(|| f(&*bs2bdp))).unwrap_or(default)
}

/// Sets packed crossfeed level (`fcut | (feed << 16)`).
#[no_mangle]
pub unsafe extern "C" fn bs2b_set_level(bs2bdp: t_bs2bdp, level: u32) {
    with_bs2b_mut(bs2bdp, (), |s| s.inner.set_level(level));
}

/// Gets packed crossfeed level.
#[no_mangle]
pub unsafe extern "C" fn bs2b_get_level(bs2bdp: t_bs2bdp) -> u32 {
    with_bs2b_ref(bs2bdp, 0, |s| s.inner.get_level())
}

/// Sets cutoff frequency in Hz (`300..=2000`).
#[no_mangle]
pub unsafe extern "C" fn bs2b_set_level_fcut(bs2bdp: t_bs2bdp, fcut: c_int) {
    with_bs2b_mut(bs2bdp, (), |s| s.inner.set_level_fcut(fcut));
}

/// Gets cutoff frequency in Hz.
#[no_mangle]
pub unsafe extern "C" fn bs2b_get_level_fcut(bs2bdp: t_bs2bdp) -> c_int {
    with_bs2b_ref(bs2bdp, 0, |s| s.inner.get_level_fcut())
}

/// Sets crossfeed level in 0.1 dB units (`10..=150`).
#[no_mangle]
pub unsafe extern "C" fn bs2b_set_level_feed(bs2bdp: t_bs2bdp, feed: c_int) {
    with_bs2b_mut(bs2bdp, (), |s| s.inner.set_level_feed(feed));
}

/// Gets crossfeed level in 0.1 dB units.
#[no_mangle]
pub unsafe extern "C" fn bs2b_get_level_feed(bs2bdp: t_bs2bdp) -> c_int {
    with_bs2b_ref(bs2bdp, 0, |s| s.inner.get_level_feed())
}

/// Gets approximate crossfeed delay in microseconds.
#[no_mangle]
pub unsafe extern "C" fn bs2b_get_level_delay(bs2bdp: t_bs2bdp) -> c_int {
    with_bs2b_ref(bs2bdp, 0, |s| s.inner.get_level_delay())
}

/// Sets sample rate in Hz (`2000..=384000`).
#[no_mangle]
pub unsafe extern "C" fn bs2b_set_srate(bs2bdp: t_bs2bdp, srate: u32) {
    with_bs2b_mut(bs2bdp, (), |s| s.inner.set_srate(srate));
}

/// Gets sample rate in Hz.
#[no_mangle]
pub unsafe extern "C" fn bs2b_get_srate(bs2bdp: t_bs2bdp) -> u32 {
    with_bs2b_ref(bs2bdp, 0, |s| s.inner.get_srate())
}

/// Clears internal filter delay state.
#[no_mangle]
pub unsafe extern "C" fn bs2b_clear(bs2bdp: t_bs2bdp) {
    with_bs2b_mut(bs2bdp, (), |s| s.inner.clear());
}

/// Returns `1` if internal filter delay state is zero, `0` otherwise.
#[no_mangle]
pub unsafe extern "C" fn bs2b_is_clear(bs2bdp: t_bs2bdp) -> c_int {
    with_bs2b_ref(bs2bdp, 1, |s| i32::from(s.inner.is_clear()))
}

#[inline]
unsafe fn process_bytes(
    bs2bdp: t_bs2bdp,
    sample: *mut c_void,
    n: c_int,
    bytes_per_frame: usize,
    f: impl FnOnce(&mut Bs2b, &mut [u8]),
) {
    if bs2bdp.is_null() || sample.is_null() || n <= 0 {
        return;
    }
    let Some(byte_len) = (n as usize).checked_mul(bytes_per_frame) else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let state = &mut *bs2bdp;
        let buf = slice::from_raw_parts_mut(sample.cast::<u8>(), byte_len);
        f(&mut state.inner, buf);
    }));
}

#[inline]
unsafe fn process_typed<T>(
    bs2bdp: t_bs2bdp,
    sample: *mut T,
    n: c_int,
    f: impl FnOnce(&mut Bs2b, &mut [T]),
) {
    if bs2bdp.is_null() || sample.is_null() || n <= 0 {
        return;
    }
    let Some(len) = (n as usize).checked_mul(2) else {
        return;
    };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        let state = &mut *bs2bdp;
        let buf = slice::from_raw_parts_mut(sample, len);
        f(&mut state.inner, buf);
    }));
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_d(bs2bdp: t_bs2bdp, sample: *mut f64, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_d);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_dbe(bs2bdp: t_bs2bdp, sample: *mut f64, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 16, Bs2b::cross_feed_dbe);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_dle(bs2bdp: t_bs2bdp, sample: *mut f64, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 16, Bs2b::cross_feed_dle);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_f(bs2bdp: t_bs2bdp, sample: *mut f32, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_f);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_fbe(bs2bdp: t_bs2bdp, sample: *mut f32, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 8, Bs2b::cross_feed_fbe);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_fle(bs2bdp: t_bs2bdp, sample: *mut f32, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 8, Bs2b::cross_feed_fle);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s32(bs2bdp: t_bs2bdp, sample: *mut i32, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_s32);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u32(bs2bdp: t_bs2bdp, sample: *mut u32, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_u32);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s32be(bs2bdp: t_bs2bdp, sample: *mut i32, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 8, Bs2b::cross_feed_s32be);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u32be(bs2bdp: t_bs2bdp, sample: *mut u32, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 8, Bs2b::cross_feed_u32be);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s32le(bs2bdp: t_bs2bdp, sample: *mut i32, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 8, Bs2b::cross_feed_s32le);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u32le(bs2bdp: t_bs2bdp, sample: *mut u32, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 8, Bs2b::cross_feed_u32le);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s24(bs2bdp: t_bs2bdp, sample: *mut c_void, n: c_int) {
    process_bytes(bs2bdp, sample, n, 6, Bs2b::cross_feed_s24);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u24(bs2bdp: t_bs2bdp, sample: *mut c_void, n: c_int) {
    process_bytes(bs2bdp, sample, n, 6, Bs2b::cross_feed_u24);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s24be(bs2bdp: t_bs2bdp, sample: *mut c_void, n: c_int) {
    process_bytes(bs2bdp, sample, n, 6, Bs2b::cross_feed_s24be);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u24be(bs2bdp: t_bs2bdp, sample: *mut c_void, n: c_int) {
    process_bytes(bs2bdp, sample, n, 6, Bs2b::cross_feed_u24be);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s24le(bs2bdp: t_bs2bdp, sample: *mut c_void, n: c_int) {
    process_bytes(bs2bdp, sample, n, 6, Bs2b::cross_feed_s24le);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u24le(bs2bdp: t_bs2bdp, sample: *mut c_void, n: c_int) {
    process_bytes(bs2bdp, sample, n, 6, Bs2b::cross_feed_u24le);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s16(bs2bdp: t_bs2bdp, sample: *mut i16, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_s16);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u16(bs2bdp: t_bs2bdp, sample: *mut u16, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_u16);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s16be(bs2bdp: t_bs2bdp, sample: *mut i16, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 4, Bs2b::cross_feed_s16be);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u16be(bs2bdp: t_bs2bdp, sample: *mut u16, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 4, Bs2b::cross_feed_u16be);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s16le(bs2bdp: t_bs2bdp, sample: *mut i16, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 4, Bs2b::cross_feed_s16le);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u16le(bs2bdp: t_bs2bdp, sample: *mut u16, n: c_int) {
    process_bytes(bs2bdp, sample.cast(), n, 4, Bs2b::cross_feed_u16le);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_s8(bs2bdp: t_bs2bdp, sample: *mut i8, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_s8);
}

#[no_mangle]
pub unsafe extern "C" fn bs2b_cross_feed_u8(bs2bdp: t_bs2bdp, sample: *mut u8, n: c_int) {
    process_typed(bs2bdp, sample, n, Bs2b::cross_feed_u8);
}

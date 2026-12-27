use std::ffi::CStr;
use std::ptr;

use bs2b::*;
use rnnoisers_core::{BS2B_CMOY_CLEVEL, BS2B_DEFAULT_CLEVEL, BS2B_JMEIER_CLEVEL};

#[test]
fn version_symbols() {
    unsafe {
        let ver = CStr::from_ptr(bs2b_runtime_version()).to_str().unwrap();
        assert_eq!(ver, "3.1.0");
        assert_eq!(bs2b_runtime_version_int(), 0x0003_0100);
        let rver = CStr::from_ptr(rnnoisers_version()).to_str().unwrap();
        assert!(!rver.is_empty());
    }
}

#[test]
fn null_pointer_guards_do_not_crash() {
    unsafe {
        bs2b_close(ptr::null_mut());
        bs2b_clear(ptr::null_mut());
        assert_eq!(bs2b_is_clear(ptr::null_mut()), 1);
        assert_eq!(bs2b_get_level(ptr::null_mut()), 0);
        assert_eq!(bs2b_get_level_fcut(ptr::null_mut()), 0);
        assert_eq!(bs2b_get_level_feed(ptr::null_mut()), 0);
        assert_eq!(bs2b_get_level_delay(ptr::null_mut()), 0);
        assert_eq!(bs2b_get_srate(ptr::null_mut()), 0);
        bs2b_set_level(ptr::null_mut(), BS2B_CMOY_CLEVEL);
        bs2b_set_level_fcut(ptr::null_mut(), 700);
        bs2b_set_level_feed(ptr::null_mut(), 60);
        bs2b_set_srate(ptr::null_mut(), 48_000);

        bs2b_cross_feed_d(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_dbe(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_dle(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_f(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_fbe(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_fle(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s32(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u32(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s32be(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u32be(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s32le(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u32le(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s24(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u24(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s24be(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u24be(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s24le(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u24le(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s16(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u16(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s16be(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u16be(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s16le(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u16le(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_s8(ptr::null_mut(), ptr::null_mut(), 4);
        bs2b_cross_feed_u8(ptr::null_mut(), ptr::null_mut(), 4);
    }
}

#[test]
fn lifecycle_and_zero_or_negative_counts() {
    unsafe {
        let h = bs2b_open();
        assert!(!h.is_null());
        assert_eq!(bs2b_get_level(h), BS2B_DEFAULT_CLEVEL);
        assert_eq!(bs2b_get_srate(h), 44_100);
        assert_eq!(bs2b_is_clear(h), 1);

        // Zero / negative counts must be no-ops.
        let mut buf = [1.0_f64, -1.0];
        bs2b_cross_feed_d(h, buf.as_mut_ptr(), 0);
        bs2b_cross_feed_d(h, buf.as_mut_ptr(), -5);
        assert_eq!(bs2b_is_clear(h), 1);

        bs2b_set_level(h, BS2B_JMEIER_CLEVEL);
        assert_eq!(bs2b_get_level_fcut(h), 650);
        assert_eq!(bs2b_get_level_feed(h), 95);
        assert_eq!(bs2b_get_level_delay(h), 280);

        // Out-of-range setters ignored.
        bs2b_set_srate(h, 500);
        assert_eq!(bs2b_get_srate(h), 44_100);
        bs2b_set_srate(h, 48_000);
        assert_eq!(bs2b_get_srate(h), 48_000);

        // Null sample pointer with valid handle must be safe.
        bs2b_cross_feed_d(h, ptr::null_mut(), 8);
        assert_eq!(bs2b_is_clear(h), 1);

        // Process and verify state flips.
        bs2b_cross_feed_d(h, buf.as_mut_ptr(), 1);
        assert_eq!(bs2b_is_clear(h), 0);
        bs2b_clear(h);
        assert_eq!(bs2b_is_clear(h), 1);

        // Struct header fields mirror getters.
        assert_eq!((*h).level, BS2B_JMEIER_CLEVEL);
        assert_eq!((*h).srate, 48_000);

        bs2b_close(h);
    }
}

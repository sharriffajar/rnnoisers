//! Differential parity and throughput harness for `rnnoisers` vs system `libbs2b.so.0`.

use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::time::Instant;

use rnnoisers_core::{
    Bs2b, Level, BS2B_CMOY_CLEVEL, BS2B_DEFAULT_CLEVEL, BS2B_JMEIER_CLEVEL, MAP_ID,
};

const RTLD_LAZY: c_int = 1;

extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
    fn dlerror() -> *const c_char;
}

type FnOpen = unsafe extern "C" fn() -> *mut c_void;
type FnClose = unsafe extern "C" fn(*mut c_void);
type FnSetLevel = unsafe extern "C" fn(*mut c_void, u32);
type FnSetSrate = unsafe extern "C" fn(*mut c_void, u32);
type FnClear = unsafe extern "C" fn(*mut c_void);
type FnVersion = unsafe extern "C" fn() -> *const c_char;
type FnVersionInt = unsafe extern "C" fn() -> c_uint;
type FnCrossD = unsafe extern "C" fn(*mut c_void, *mut f64, c_int);
type FnCrossF = unsafe extern "C" fn(*mut c_void, *mut f32, c_int);
type FnCrossS32 = unsafe extern "C" fn(*mut c_void, *mut i32, c_int);
type FnCrossS16 = unsafe extern "C" fn(*mut c_void, *mut i16, c_int);
type FnCrossU8 = unsafe extern "C" fn(*mut c_void, *mut u8, c_int);

struct SysBs2b {
    handle: *mut c_void,
    open: FnOpen,
    close: FnClose,
    set_level: FnSetLevel,
    set_srate: FnSetSrate,
    clear: FnClear,
    version: FnVersion,
    version_int: FnVersionInt,
    cross_d: FnCrossD,
    cross_f: FnCrossF,
    cross_s32: FnCrossS32,
    cross_s16: FnCrossS16,
    cross_u8: FnCrossU8,
}

impl SysBs2b {
    unsafe fn load(path: &str) -> Result<Self, String> {
        let c_path = CString::new(path).unwrap();
        let handle = dlopen(c_path.as_ptr(), RTLD_LAZY);
        if handle.is_null() {
            let err = dlerror();
            let msg = if err.is_null() {
                "unknown dlopen error".to_string()
            } else {
                CStr::from_ptr(err).to_string_lossy().into_owned()
            };
            return Err(format!("dlopen({path}) failed: {msg}"));
        }
        macro_rules! sym {
            ($name:expr, $ty:ty) => {{
                let cname = CString::new($name).unwrap();
                let ptr = dlsym(handle, cname.as_ptr());
                if ptr.is_null() {
                    dlclose(handle);
                    return Err(format!("missing symbol {}", $name));
                }
                std::mem::transmute::<*mut c_void, $ty>(ptr)
            }};
        }
        Ok(Self {
            handle,
            open: sym!("bs2b_open", FnOpen),
            close: sym!("bs2b_close", FnClose),
            set_level: sym!("bs2b_set_level", FnSetLevel),
            set_srate: sym!("bs2b_set_srate", FnSetSrate),
            clear: sym!("bs2b_clear", FnClear),
            version: sym!("bs2b_runtime_version", FnVersion),
            version_int: sym!("bs2b_runtime_version_int", FnVersionInt),
            cross_d: sym!("bs2b_cross_feed_d", FnCrossD),
            cross_f: sym!("bs2b_cross_feed_f", FnCrossF),
            cross_s32: sym!("bs2b_cross_feed_s32", FnCrossS32),
            cross_s16: sym!("bs2b_cross_feed_s16", FnCrossS16),
            cross_u8: sym!("bs2b_cross_feed_u8", FnCrossU8),
        })
    }
}

impl Drop for SysBs2b {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                dlclose(self.handle);
            }
        }
    }
}

fn gen_stereo_f64(frames: usize, srate: u32) -> Vec<f64> {
    let mut out = vec![0.0_f64; frames * 2];
    let mut rng: u64 = 0xDEAD_BEEF_CAFE_BABE;
    for i in 0..frames {
        let t = (i as f64) / (srate as f64);
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let n = ((rng >> 33) as f64 / (1u64 << 31) as f64) * 0.2 - 0.1;
        // Asymmetric stereo signal exercising both lowpass crossfeed and highboost.
        let l = 0.45 * (2.0 * std::f64::consts::PI * 220.0 * t).sin()
            + 0.25 * (2.0 * std::f64::consts::PI * 1800.0 * t).sin()
            + n;
        let r = 0.40 * (2.0 * std::f64::consts::PI * 440.0 * t).cos()
            + 0.20 * (2.0 * std::f64::consts::PI * 4200.0 * t).sin()
            - n * 0.7;
        out[2 * i] = l.clamp(-0.98, 0.98);
        out[2 * i + 1] = r.clamp(-0.98, 0.98);
    }
    out
}

fn stats_f64(reference: &[f64], actual: &[f64]) -> (f64, f64) {
    let mut sig_pow = 0.0_f64;
    let mut err_pow = 0.0_f64;
    let mut max_err = 0.0_f64;
    for (r, a) in reference.iter().zip(actual.iter()) {
        let e = (r - a).abs();
        if e > max_err {
            max_err = e;
        }
        sig_pow += r * r;
        err_pow += e * e;
    }
    let snr_db = if err_pow == 0.0 {
        f64::INFINITY
    } else {
        10.0 * (sig_pow / err_pow).log10()
    };
    (snr_db, max_err)
}

fn main() {
    println!("rnnoisers differential harness (map node: {MAP_ID})");
    let lib_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "/lib/x86_64-linux-gnu/libbs2b.so.0".to_string());

    let sys = match unsafe { SysBs2b::load(&lib_path) } {
        Ok(s) => s,
        Err(e) => {
            eprintln!("ERROR: {e}");
            std::process::exit(1);
        }
    };

    unsafe {
        let ver = CStr::from_ptr((sys.version)()).to_string_lossy();
        let ver_int = (sys.version_int)();
        println!("Reference: {lib_path} (version {ver}, int 0x{ver_int:08x})");
    }

    let levels = [
        ("default", BS2B_DEFAULT_CLEVEL),
        ("cmoy", BS2B_CMOY_CLEVEL),
        ("jmeier", BS2B_JMEIER_CLEVEL),
        ("custom(500,80)", Level::Custom { fcut: 500, feed: 80 }.to_raw()),
    ];
    let srates = [8_000_u32, 22_050, 44_100, 48_000, 96_000, 192_000];
    let frames = 8_192_usize;

    println!("\n=== f64 Differential Parity (Level x Sample Rate) ===");
    println!("{:<16} {:>8} {:>14} {:>14}", "Level", "SR (Hz)", "SNR (dB)", "Max Abs Err");
    let mut worst_err_f64 = 0.0_f64;

    for (name, lvl) in levels {
        for sr in srates {
            let mut ref_buf = gen_stereo_f64(frames, sr);
            let mut rs_buf = ref_buf.clone();

            unsafe {
                let h = (sys.open)();
                (sys.set_srate)(h, sr);
                (sys.set_level)(h, lvl);
                (sys.clear)(h);
                (sys.cross_d)(h, ref_buf.as_mut_ptr(), frames as c_int);
                (sys.close)(h);
            }

            let mut rs = Bs2b::new();
            rs.set_srate(sr);
            rs.set_level(lvl);
            rs.clear();
            rs.cross_feed_d(&mut rs_buf);

            let (snr, max_err) = stats_f64(&ref_buf, &rs_buf);
            if max_err > worst_err_f64 {
                worst_err_f64 = max_err;
            }
            let snr_str = if snr.is_infinite() {
                "inf".to_string()
            } else {
                format!("{snr:.2}")
            };
            println!("{name:<16} {sr:>8} {snr_str:>14} {max_err:>14.3e}");
        }
    }

    println!("\n=== Multi-Format Parity (default @ 44100 Hz) ===");
    let base_f64 = gen_stereo_f64(frames, 44_100);
    let mut all_ok = worst_err_f64 < 1e-12;

    // f32
    {
        let mut r: Vec<f32> = base_f64.iter().map(|&v| v as f32).collect();
        let mut a = r.clone();
        unsafe {
            let h = (sys.open)();
            (sys.cross_f)(h, r.as_mut_ptr(), frames as c_int);
            (sys.close)(h);
        }
        Bs2b::new().cross_feed_f(&mut a);
        let rf: Vec<f64> = r.iter().map(|&v| v as f64).collect();
        let af: Vec<f64> = a.iter().map(|&v| v as f64).collect();
        let (snr, err) = stats_f64(&rf, &af);
        println!("f32 : SNR = {:>8.2} dB, max_err = {:.3e}", snr, err);
        all_ok &= err < 1e-6;
    }

    // s32
    {
        let mut r: Vec<i32> = base_f64.iter().map(|&v| (v * 2_000_000_000.0) as i32).collect();
        let mut a = r.clone();
        unsafe {
            let h = (sys.open)();
            (sys.cross_s32)(h, r.as_mut_ptr(), frames as c_int);
            (sys.close)(h);
        }
        Bs2b::new().cross_feed_s32(&mut a);
        let max_lsb = r.iter().zip(a.iter()).map(|(x, y)| (*x as i64 - *y as i64).abs()).max().unwrap_or(0);
        println!("s32 : max_diff = {max_lsb} LSB");
        all_ok &= max_lsb <= 1;
    }

    // s16
    {
        let mut r: Vec<i16> = base_f64.iter().map(|&v| (v * 30_000.0) as i16).collect();
        let mut a = r.clone();
        unsafe {
            let h = (sys.open)();
            (sys.cross_s16)(h, r.as_mut_ptr(), frames as c_int);
            (sys.close)(h);
        }
        Bs2b::new().cross_feed_s16(&mut a);
        let max_lsb = r.iter().zip(a.iter()).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap_or(0);
        println!("s16 : max_diff = {max_lsb} LSB");
        all_ok &= max_lsb <= 1;
    }

    // u8
    {
        let mut r: Vec<u8> = base_f64.iter().map(|&v| (v * 120.0 + 128.0) as u8).collect();
        let mut a = r.clone();
        unsafe {
            let h = (sys.open)();
            (sys.cross_u8)(h, r.as_mut_ptr(), frames as c_int);
            (sys.close)(h);
        }
        Bs2b::new().cross_feed_u8(&mut a);
        let max_lsb = r.iter().zip(a.iter()).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap_or(0);
        println!("u8  : max_diff = {max_lsb} LSB");
        all_ok &= max_lsb <= 1;
    }

    // Throughput benchmark: 100 seconds of 44.1 kHz stereo f32 audio.
    let bench_sr = 44_100_u32;
    let bench_secs = 10.0_f64;
    let bench_frames = (bench_sr as f64 * bench_secs) as usize;
    let base_f32: Vec<f32> = gen_stereo_f64(bench_frames, bench_sr).into_iter().map(|v| v as f32).collect();

    let mut sys_buf = base_f32.clone();
    let t0 = Instant::now();
    unsafe {
        let h = (sys.open)();
        (sys.set_srate)(h, bench_sr);
        (sys.cross_f)(h, sys_buf.as_mut_ptr(), bench_frames as c_int);
        (sys.close)(h);
    }
    let sys_elapsed = t0.elapsed().as_secs_f64();

    let mut rs_buf = base_f32;
    let mut rs = Bs2b::with_config(Level::Default, bench_sr);
    let t1 = Instant::now();
    rs.cross_feed_f(&mut rs_buf);
    let rs_elapsed = t1.elapsed().as_secs_f64();

    println!("\n=== Throughput Benchmark ({bench_secs:.0}s stereo f32 @ {bench_sr} Hz) ===");
    println!("libbs2b C   : {:>7.3} ms ({:>8.1}x realtime)", sys_elapsed * 1e3, bench_secs / sys_elapsed);
    println!("rnnoisers RS: {:>7.3} ms ({:>8.1}x realtime)", rs_elapsed * 1e3, bench_secs / rs_elapsed);
    println!("Ratio RS/C  : {:>7.2}x", sys_elapsed / rs_elapsed);

    if !all_ok {
        eprintln!("\nFAIL: parity threshold exceeded (worst f64 err = {worst_err_f64:.3e})");
        std::process::exit(1);
    }
    println!("\nPASS: all differential parity checks green (worst f64 err = {worst_err_f64:.3e})");
}

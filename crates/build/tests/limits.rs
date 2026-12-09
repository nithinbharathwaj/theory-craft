//! Local limit tests for hostile build codes, on native and on WASM (Node).
//!
//! A counting global allocator measures the peak bytes held while each input is rejected. Every
//! test holds `SERIAL` for its whole body, so no other test allocates during a measurement.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers, or
// `wasm_bindgen_test` functions, as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::error::Error;
use std::io::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE;
use tc_build::{BuildError, Limits, decode, encode};
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static SERIAL: Mutex<()> = Mutex::new(());

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn grew(bytes: usize) {
    let now = CURRENT.fetch_add(bytes, SeqCst) + bytes;
    PEAK.fetch_max(now, SeqCst);
}

// SAFETY: every method forwards to `System` unchanged and only updates counters.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            grew(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        CURRENT.fetch_sub(layout.size(), SeqCst);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            if new_size >= layout.size() {
                grew(new_size - layout.size());
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, SeqCst);
            }
        }
        new
    }
}

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` and returns its result with the peak bytes allocated above the starting level.
fn peak<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let base = CURRENT.load(SeqCst);
    PEAK.store(base, SeqCst);
    let out = f();
    (out, PEAK.load(SeqCst) - base)
}

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

/// Compresses `len` zero bytes as zlib or gzip without materialising them, and encodes the
/// result as a code.
fn zero_bomb(len: usize, gzip: bool) -> String {
    let block = vec![0u8; 64 * KIB];
    let level = flate2::Compression::best();
    let compressed = if gzip {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), level);
        for _ in 0..len / block.len() {
            encoder.write_all(&block).unwrap();
        }
        encoder.finish().unwrap()
    } else {
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), level);
        for _ in 0..len / block.len() {
            encoder.write_all(&block).unwrap();
        }
        encoder.finish().unwrap()
    };
    URL_SAFE.encode(compressed)
}

/// Asserts that no rendering of `err` (Display, Debug, any source) contains `needle`.
fn assert_no_input(err: &BuildError, needle: &str) {
    let mut source: Option<&dyn Error> = Some(err);
    while let Some(current) = source {
        let shown = format!("{current} {current:?}");
        assert!(!shown.contains(needle), "{shown}");
        source = current.source();
    }
}

#[test]
fn decompression_bomb_stops_at_the_output_cap() {
    let _serial = serial();
    for gzip in [false, true] {
        let code = zero_bomb(64 * MIB, gzip);
        let (result, bytes) = peak(|| decode(&code, &Limits::default()));
        assert!(matches!(result, Err(BuildError::XmlTooLarge { max }) if max == 16 * MIB));
        assert!(bytes <= 16 * MIB + 256 * KIB, "gzip {gzip}: peak {bytes}");
    }
}

#[test]
fn output_cap_is_inclusive() {
    let _serial = serial();
    let limits = Limits {
        max_xml_bytes: 64 * KIB,
        ..Limits::default()
    };
    for gzip in [false, true] {
        assert_eq!(
            decode(&zero_bomb(64 * KIB, gzip), &limits).unwrap().len(),
            64 * KIB
        );
        let err = decode(&zero_bomb(128 * KIB, gzip), &limits).unwrap_err();
        assert!(matches!(err, BuildError::XmlTooLarge { .. }), "gzip {gzip}");
    }
    let limits = Limits {
        max_xml_bytes: 1000,
        ..Limits::default()
    };
    assert_eq!(decode(&encode(&[7; 1000]), &limits).unwrap().len(), 1000);
    let err = decode(&encode(&[7; 1001]), &limits).unwrap_err();
    assert!(matches!(err, BuildError::XmlTooLarge { max: 1000 }));
}

#[test]
fn oversized_code_is_rejected_before_decoding() {
    let _serial = serial();
    let code = "A".repeat(2 * MIB + 1);
    let (result, bytes) = peak(|| decode(&code, &Limits::default()));
    assert!(matches!(result, Err(BuildError::CodeTooLarge { len, .. }) if len == 2 * MIB + 1));
    assert_eq!(bytes, 0);
}

#[test]
fn malformed_codes_are_typed_errors() {
    let _serial = serial();
    let limits = Limits::default();
    // Base64 decoding drops what it cannot use, as PoB2 does; the stream then fails.
    for bad in ["", "abc$def", "A", "AAAA=A", "$$$", "\u{2014}"] {
        let err = decode(bad, &limits).unwrap_err();
        assert!(
            matches!(err, BuildError::Truncated | BuildError::Corrupt),
            "{bad}"
        );
    }
    let xml = b"<Build/>".repeat(50);
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(&xml).unwrap();
    for compressed in [
        URL_SAFE.decode(encode(&xml)).unwrap(),
        gzip.finish().unwrap(),
    ] {
        for cut in 0..compressed.len() {
            let err = decode(&URL_SAFE.encode(&compressed[..cut]), &limits).unwrap_err();
            assert!(matches!(err, BuildError::Truncated), "{cut}");
        }
        let mut flipped = compressed;
        let last = flipped.len() - 1;
        flipped[last] ^= 1;
        let err = decode(&URL_SAFE.encode(&flipped), &limits).unwrap_err();
        assert!(matches!(err, BuildError::Corrupt));
    }
    let not_zlib = URL_SAFE.encode(b"<PathOfBuilding2/>");
    assert!(matches!(
        decode(&not_zlib, &limits),
        Err(BuildError::Corrupt)
    ));
}

#[test]
fn code_errors_carry_no_input_text() {
    let _serial = serial();
    for code in ["secret$", "c2VjcmV0c2VjcmV0"] {
        assert_no_input(&decode(code, &Limits::default()).unwrap_err(), "secret");
    }
}

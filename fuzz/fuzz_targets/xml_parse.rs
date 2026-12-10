#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_build::Limits;

fuzz_target!(|xml: &[u8]| {
    let _ = tc_build::parse(xml, &Limits::default());
});

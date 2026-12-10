#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_build::{Build, Limits};

fuzz_target!(|xml: &[u8]| {
    let _ = Build::from_xml(xml, &Limits::default());
});

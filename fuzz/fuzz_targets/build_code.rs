#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_build::{Build, Limits};

fuzz_target!(|code: &str| {
    let limits = Limits::default();
    if let Ok(xml) = tc_build::decode(code, &limits) {
        let _ = Build::from_xml(&xml, &limits);
    }
});

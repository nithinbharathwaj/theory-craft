#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_build::{Build, Limits};
use tc_core::RequestBudget;

fuzz_target!(|code: &str| {
    let limits = Limits::default();
    let budget = &mut RequestBudget::default();
    if let Ok(xml) = tc_build::decode(code, &limits, budget) {
        let _ = Build::from_xml(&xml, &limits, budget);
    }
});

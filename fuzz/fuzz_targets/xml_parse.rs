#![no_main]

use libfuzzer_sys::fuzz_target;
use tc_build::Limits;
use tc_core::RequestBudget;

fuzz_target!(|xml: &[u8]| {
    let _ = tc_build::parse(xml, &Limits::default(), &mut RequestBudget::default());
});

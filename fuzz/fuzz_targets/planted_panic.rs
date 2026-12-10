#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    #[expect(clippy::panic, reason = "the crash the issue-filing test expects")]
    if data.starts_with(b"tc") {
        panic!("planted panic");
    }
});

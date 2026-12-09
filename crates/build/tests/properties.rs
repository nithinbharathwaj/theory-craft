//! Property tests: round-trips, and no panic on arbitrary input (native only).

#![cfg(not(target_arch = "wasm32"))]

use proptest::collection::vec;
use proptest::prelude::*;
use proptest::test_runner::{Config, RngSeed};
use tc_build::{Limits, decode, encode};

fn config() -> Config {
    Config {
        cases: 1000,
        rng_seed: RngSeed::Fixed(0x7c_b111d),
        failure_persistence: None,
        ..Config::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn code_round_trips(xml in vec(any::<u8>(), 0..2048)) {
        let code = encode(&xml);
        let back = decode(&code, &Limits::default()).unwrap();
        prop_assert_eq!(&back, &xml);
        prop_assert_eq!(encode(&back), code);
    }

    #[test]
    fn decode_never_panics(code in "[A-Za-z0-9+/_=\\- \n$]{0,512}") {
        let _ = decode(&code, &Limits::default());
    }

    #[test]
    fn corrupted_codes_never_panic(xml in vec(any::<u8>(), 0..512), at in any::<usize>(), byte in any::<u8>()) {
        let mut code = encode(&xml).into_bytes();
        let len = code.len();
        code[at % len] = byte;
        let _ = decode(&String::from_utf8_lossy(&code), &Limits::default());
    }
}

//! The publication allowlist against the builds PoB2 writes.

#![cfg(all(feature = "publish", not(target_arch = "wasm32")))]

use std::fs;
use std::path::Path;

use tc_build::Allowlist;

#[test]
fn every_l4_golden_build_is_publishable() {
    let allowlist = Allowlist::pinned().unwrap();
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/golden/L4");
    let mut count = 0;
    for dir in fs::read_dir(golden).unwrap() {
        let path = dir.unwrap().path().join("build.xml");
        let xml = fs::read(&path).unwrap();
        if let Err(err) = allowlist.publish(&xml) {
            panic!(
                "{}: {err}: {:?}",
                path.display(),
                std::error::Error::source(&err)
            );
        }
        count += 1;
    }
    assert!(count > 0, "no L4 golden builds found");
}

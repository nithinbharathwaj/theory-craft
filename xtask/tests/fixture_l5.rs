//! The committed L5 builds hold only what the publication allowlist allows.

use std::path::Path;

#[test]
fn committed_l5_builds_are_sanitised() {
    xtask::fixture::l5::check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap();
}

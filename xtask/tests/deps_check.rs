//! Runs the real `cargo tree` invocation on fixture workspaces.

use std::path::Path;

use xtask::deps_check::violations_in;

#[test]
fn optional_feature_chain_to_modparser_fails() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/optional-parser");
    let found = violations_in(&fixture).unwrap();
    assert!(
        found.contains(&"tc-engine must not depend on tc-modparser".to_owned()),
        "{found:?}"
    );
}

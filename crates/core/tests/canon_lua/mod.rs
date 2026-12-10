//! Cross-language round trips through `harness/lua/canon_roundtrip.lua` (PLAN M0-06, gate tier).
//! They need Docker and `cargo xtask pob fetch`, so the tests that use this module are ignored by
//! default. Run them with `cargo test -p tc-core -- --ignored`.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use tc_core::canon::{self, CanonValue};

/// The input lines for `values`: each value's nested encoding, followed by its flattened
/// encoding when it has one.
pub fn lines(values: &[CanonValue]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| {
            let flat = canon::encode_flat(value).ok();
            [
                Some(format!("nested {}", canon::encode(value))),
                flat.map(|f| format!("flat {f}")),
            ]
        })
        .flatten()
        .collect()
}

/// Asserts that `tc_core::canon` decodes every `nested <json>` or `flat <json>` line of `text`
/// and encodes it back to the same bytes.
fn assert_rust_reproduces(file: &str, text: &str) {
    for (n, line) in text.lines().enumerate() {
        let at = format!("{file}:{}", n + 1);
        let (form, json) = line.split_once(' ').unwrap_or_default();
        let again = match form {
            "nested" => canon::decode(json.as_bytes()).map(|value| canon::encode(&value)),
            "flat" => {
                canon::decode_flat(json.as_bytes()).and_then(|value| canon::encode_flat(&value))
            }
            _ => panic!("{at}: not a `nested` or `flat` line"),
        };
        assert_eq!(again.unwrap_or_else(|e| panic!("{at}: {e}")), json, "{at}");
    }
}

/// Writes `lines` to `tests/crosscheck/fixtures/canon_roundtrip/<name>.txt`, runs
/// `canon_roundtrip` on it in the harness, and asserts byte identity in both directions:
///
/// - Rust → Lua → Rust: Lua gives back every input line, Rust's own encoding, unchanged;
/// - Lua → Rust → Lua: Rust reproduces every line of `native.txt`, Lua's encodings of its own
///   tables. The script has already checked that Lua reproduces every line it writes.
pub fn assert_round_trips(name: &str, lines: &[String]) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let input = format!("canon_roundtrip/{name}.txt");
    let fixtures = root.join("tests/crosscheck/fixtures");
    fs::create_dir_all(fixtures.join("canon_roundtrip")).unwrap();
    fs::write(fixtures.join(&input), lines.join("\n") + "\n").unwrap();

    let run = Command::new(env!("CARGO"))
        .args(["xtask", "harness", "run", "canon_roundtrip", &input])
        .current_dir(&root)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "harness run failed:\n{stderr}");
    let output = format!(".cache/harness/canon_roundtrip/{name}.txt");
    let native = ".cache/harness/canon_roundtrip/native.txt";
    let stdout = String::from_utf8(run.stdout).unwrap();
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [output.as_str(), native]
    );

    let lua = fs::read_to_string(root.join(&output)).unwrap();
    assert_eq!(lua.lines().count(), lines.len(), "{output}");
    for (n, (got, want)) in lua.lines().zip(lines).enumerate() {
        assert_eq!(got, want, "{output}:{}", n + 1);
    }
    assert_rust_reproduces(native, &fs::read_to_string(root.join(native)).unwrap());
}

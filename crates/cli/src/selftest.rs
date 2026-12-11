//! Eval kind `selftest`: the synthetic items of the gate's positive self-test corpus
//! (docs/design/crosscheck.md §14.4).
//!
//! An input is `{"terms": [<number>...]}`. The answer folds the terms left to right into their
//! `count`, their `sum` from 0 and their `product` from 1, so the order of the additions shows in
//! the bits of the result.

use std::fs::File;
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use tc_crosscheck::driver::read_capped;

/// The largest input file read.
pub const INPUT_CAP: u64 = 1 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    terms: Vec<f64>,
}

/// Answers the item whose input is `input`, a path relative to `inputs`. The error is a short
/// fixed message.
pub fn answer(inputs: &Path, input: &str) -> Result<Value, &'static str> {
    let relative = !input.is_empty()
        && input
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..");
    if !relative {
        return Err("input path is not relative");
    }
    let file = File::open(inputs.join(input)).map_err(|_| "input unreadable")?;
    let bytes = read_capped("input", file, INPUT_CAP).map_err(|_| "input unreadable")?;
    let Input { terms } =
        serde_json::from_slice(&bytes).map_err(|_| "input is not a selftest input")?;
    let mut sum = 0.0;
    let mut product = 1.0;
    for term in &terms {
        sum += term;
        product *= term;
    }
    if !(sum.is_finite() && product.is_finite()) {
        return Err("result is not finite");
    }
    Ok(json!({ "count": terms.len(), "sum": sum, "product": product }))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn corpus() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crosscheck/selftest")
    }

    #[test]
    fn answer_every_corpus_item_matches_its_expected_bits() {
        let names = ["cancellation", "single", "sum-tenths", "thirds"];
        for name in names {
            let got = answer(&corpus().join("inputs"), &format!("{name}.json")).unwrap();
            let expected = fs::read(corpus().join(format!("expected/{name}.json"))).unwrap();
            let expected: Value = serde_json::from_slice(&expected).unwrap();
            for key in ["count", "sum", "product"] {
                let bits = |v: &Value| v[key].as_f64().unwrap().to_bits();
                assert_eq!(bits(&got), bits(&expected), "{name} {key}");
            }
        }
    }

    #[test]
    fn answer_sums_left_to_right_from_zero() {
        let dir = std::env::temp_dir().join(format!("tc-selftest-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.json"), br#"{"terms":[1e16,1,-1e16]}"#).unwrap();
        fs::write(dir.join("empty.json"), br#"{"terms":[]}"#).unwrap();
        let got = answer(&dir, "a.json").unwrap();
        let empty = answer(&dir, "empty.json").unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(got, json!({ "count": 3, "sum": 0.0, "product": -1e32 }));
        assert_eq!(empty, json!({ "count": 0, "sum": 0.0, "product": 1.0 }));
    }

    #[test]
    fn answer_bad_paths_inputs_and_overflow_are_errors() {
        let dir = std::env::temp_dir().join(format!("tc-selftest-bad-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/ok.json"), br#"{"terms":[1]}"#).unwrap();
        fs::write(dir.join("extra.json"), br#"{"terms":[1],"x":1}"#).unwrap();
        fs::write(dir.join("big.json"), br#"{"terms":[1e300,1e300]}"#).unwrap();
        let cases = [
            ("/etc/passwd", "input path is not relative"),
            ("sub/../sub/ok.json", "input path is not relative"),
            ("./sub/ok.json", "input path is not relative"),
            ("", "input path is not relative"),
            ("missing.json", "input unreadable"),
            ("extra.json", "input is not a selftest input"),
            ("big.json", "result is not finite"),
        ];
        let got: Vec<_> = cases.iter().map(|(input, _)| answer(&dir, input)).collect();
        let nested = answer(&dir, "sub/ok.json");
        fs::remove_dir_all(&dir).unwrap();
        for ((input, expected), got) in cases.iter().zip(got) {
            assert_eq!(got, Err(*expected), "{input}");
        }
        assert_eq!(nested.unwrap()["count"], 1);
    }
}

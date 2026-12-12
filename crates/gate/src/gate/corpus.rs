//! The positive self-test corpus, `tests/crosscheck/selftest/` (docs/design/crosscheck.md
//! §14.4, §14.5): synthetic items of eval kind `selftest` that a healthy candidate answers
//! correctly, and the only protected inventory until real eval kinds join it.
//!
//! `plan` stages each item's input from BASE's checkout; `evaluate` holds each answer to the
//! item's expected output with the BASE comparator. Expected outputs never leave BASE.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use tc_canon::{self as canon, CanonValue, TypedPath};
use tc_judge::compare::{Applicable, ClosedPrefixes, Scope, Verdict, compare};
use tc_judge::driver::plan::{PlanItem, RunName, StagedFile};
use tc_judge::driver::sha256_hex;
use tc_judge::tolerance::{Level, Tolerance};

use super::read_file_capped;

/// The corpus directory, relative to the checkout.
pub const DIR: &str = "tests/crosscheck/selftest";

/// The eval kind of every item.
pub const KIND: &str = "selftest";

/// The largest corpus file read.
const FILE_CAP: u64 = 1 << 20;

/// The level the comparator resolves tolerance overrides at; the self-test tolerance has none.
const LEVEL: Level = Level::L1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    #[serde(rename = "schema")]
    _schema: InventorySchema,
    items: Vec<String>,
}

#[derive(Deserialize)]
enum InventorySchema {
    #[serde(rename = "selftest.v1")]
    V1,
}

/// One corpus item: its input bytes and the answer it must get.
#[derive(Debug)]
struct Item {
    name: String,
    input: Vec<u8>,
    expected: CanonValue,
}

/// The loaded corpus.
#[derive(Debug)]
pub struct Corpus {
    tolerance: Tolerance,
    items: Vec<Item>,
}

/// What the BASE comparator decided about one item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judged {
    /// Every expected key matched within tolerance.
    Pass,
    /// The answer did not match; the reason is fixed text and BASE's typed paths.
    Fail(String),
}

impl Corpus {
    /// Loads the corpus from the checkout at `root`.
    pub fn load(root: &Path) -> Result<Self> {
        let dir = root.join(DIR);
        let read = |rel: &str| read_file_capped(&dir.join(rel), FILE_CAP);
        let inventory: Inventory = toml::from_slice(&read("inventory.toml")?)
            .context("parsing the self-test inventory.toml")?;
        let tolerance = String::from_utf8(read("tolerance.toml")?)
            .context("reading the self-test tolerance.toml")?;
        let tolerance =
            Tolerance::from_toml(&tolerance).context("loading the self-test tolerance.toml")?;
        ensure!(
            !inventory.items.is_empty(),
            "the self-test inventory lists no item"
        );
        let mut names = BTreeSet::new();
        if let Some(twice) = inventory.items.iter().find(|n| !names.insert(*n)) {
            bail!("the self-test inventory lists {twice:?} twice");
        }
        let items = inventory
            .items
            .into_iter()
            .map(|name| {
                let named = name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
                ensure!(
                    named && !name.is_empty(),
                    "bad self-test item name {name:?}"
                );
                let expected = read(&format!("expected/{name}.json"))?;
                let expected = canon::decode(&expected)
                    .with_context(|| format!("decoding expected/{name}.json"))?;
                ensure!(
                    canon::flatten(&expected).is_ok(),
                    "expected/{name}.json is not a non-empty table"
                );
                let input = read(&format!("inputs/{name}.json"))?;
                Ok(Item {
                    name,
                    input,
                    expected,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self { tolerance, items })
    }

    /// Writes every item's input under `inputs/selftest/` and returns the plan items and the
    /// staged files, in inventory order.
    pub fn stage(&self, inputs: &Path) -> Result<(Vec<PlanItem>, Vec<StagedFile>)> {
        let dir = inputs.join(KIND);
        fs::create_dir(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let mut items = Vec::new();
        let mut files = Vec::new();
        for item in &self.items {
            let path = format!("{KIND}/{}.json", item.name);
            fs::write(inputs.join(&path), &item.input)
                .with_context(|| format!("staging {path}"))?;
            items.push(PlanItem {
                id: item_id(&item.name),
                run: RunName::Regression,
                kind: KIND.to_owned(),
                input: path.clone(),
                data: None,
            });
            files.push(StagedFile {
                path,
                sha256: sha256_hex(&item.input),
            });
        }
        Ok((items, files))
    }

    /// The expected output of item `id`, if the corpus holds it.
    #[must_use]
    pub fn expected(&self, id: &str) -> Option<&CanonValue> {
        self.items
            .iter()
            .find(|item| item_id(&item.name) == id)
            .map(|item| &item.expected)
    }

    /// Holds `output`, the candidate's answer for item `id`, to the item's expected output: every
    /// expected key must be present and match within the self-test tolerance.
    #[must_use]
    pub fn judge(&self, id: &str, output: &serde_json::Value) -> Judged {
        let Some(expected) = self.expected(id) else {
            return Judged::Fail("no such item in BASE's self-test corpus".to_owned());
        };
        let actual = serde_json::to_vec(output)
            .ok()
            .and_then(|bytes| canon::decode(&bytes).ok());
        let Some(actual) = actual else {
            return Judged::Fail("the output is not in the canonical form".to_owned());
        };
        let Ok(actual) = canon::flatten(&actual) else {
            return Judged::Fail("the output is not a table".to_owned());
        };
        match self.compare(expected, &actual) {
            Ok(failed) if failed.is_empty() => Judged::Pass,
            Ok(failed) => Judged::Fail(failed.join(", ")),
            Err(reason) => Judged::Fail(reason),
        }
    }

    /// The expected keys that did not pass, each as `<path> <verdict>`.
    fn compare(
        &self,
        expected: &CanonValue,
        actual: &std::collections::BTreeMap<TypedPath, &CanonValue>,
    ) -> Result<Vec<String>, String> {
        let base = |what: &str| format!("BASE {what}");
        let expected = canon::flatten(expected).map_err(|_| base("expected output"))?;
        let keys: Vec<&str> = expected.keys().map(TypedPath::as_str).collect();
        let applicable = Applicable::new(&keys, &[], &[]).map_err(|_| base("expected keys"))?;
        let closed = ClosedPrefixes::default();
        let scope = Scope {
            level: LEVEL,
            applicable: &applicable,
            closed: &closed,
        };
        let comparison =
            compare(&self.tolerance, &scope, &expected, actual).map_err(|_| base("tolerance"))?;
        Ok(comparison
            .gate
            .iter()
            .filter(|(_, verdict)| **verdict != Verdict::Pass)
            .map(|(path, verdict)| format!("{path} {}", label(*verdict)))
            .collect())
    }
}

/// Every file of the corpus in the checkout at `root`, as paths relative to `root`, sorted.
pub fn files(root: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    let mut dirs = vec![DIR.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(root.join(&dir)).with_context(|| format!("listing {dir}"))? {
            let entry = entry.with_context(|| format!("listing {dir}"))?;
            let name = entry.file_name();
            let name = name
                .to_str()
                .context("a self-test file name is not UTF-8")?;
            let path = format!("{dir}/{name}");
            if entry.file_type()?.is_dir() {
                dirs.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// The plan item id of corpus item `name`.
fn item_id(name: &str) -> String {
    format!("{KIND}.{name}")
}

fn label(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Pass => "PASS",
        Verdict::Fail => "FAIL",
        Verdict::Missing => "MISSING",
        Verdict::Present => "PRESENT",
        Verdict::Excluded => "EXCLUDED",
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;
    use crate::git::tests::scratch;

    /// The checkout this test runs in.
    pub(crate) fn workspace() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    /// Every corpus file, as `(path from the checkout, text)`.
    pub(crate) fn corpus_files() -> Vec<(String, String)> {
        let files = files(workspace()).unwrap();
        let text = |path: &String| fs::read_to_string(workspace().join(path)).unwrap();
        files
            .iter()
            .map(|path| (path.clone(), text(path)))
            .collect()
    }

    /// `value` moved `ulps` representable doubles away from zero.
    fn away(value: f64, ulps: u64) -> f64 {
        f64::from_bits(value.to_bits() + ulps)
    }

    #[test]
    fn load_stage_lists_every_item_in_inventory_order_with_its_input_digest() {
        let corpus = Corpus::load(workspace()).unwrap();
        let tmp = scratch("corpus-stage");
        let (items, files) = corpus.stage(tmp.path()).unwrap();
        let ids: Vec<&str> = items.iter().map(|item| item.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "selftest.cancellation",
                "selftest.single",
                "selftest.sum-tenths",
                "selftest.thirds"
            ]
        );
        assert!(items.iter().all(|item| item.kind == KIND));
        assert!(items.iter().all(|item| item.run == RunName::Regression));
        for (item, file) in items.iter().zip(&files) {
            assert_eq!(item.input, file.path);
            let staged = fs::read(tmp.path().join(&file.path)).unwrap();
            assert_eq!(sha256_hex(&staged), file.sha256);
        }
        let single = fs::read(tmp.path().join("selftest/single.json")).unwrap();
        assert_eq!(
            single,
            fs::read(workspace().join(DIR).join("inputs/single.json")).unwrap()
        );
    }

    #[test]
    fn judge_the_expected_answer_passes_even_in_another_json_spelling() {
        let corpus = Corpus::load(workspace()).unwrap();
        let answer =
            json!({ "sum": 0.6000000000000001, "product": 0.006000000000000001, "count": 3 });
        assert_eq!(corpus.judge("selftest.sum-tenths", &answer), Judged::Pass);
    }

    #[test]
    fn judge_four_ulps_off_passes_and_five_fail() {
        let corpus = Corpus::load(workspace()).unwrap();
        let answer = |ulps| json!({ "count": 3, "sum": away(0.6000000000000001, ulps), "product": 0.006000000000000001 });
        assert_eq!(
            corpus.judge("selftest.sum-tenths", &answer(4)),
            Judged::Pass
        );
        assert_eq!(
            corpus.judge("selftest.sum-tenths", &answer(5)),
            Judged::Fail("/sum FAIL".to_owned())
        );
    }

    #[test]
    fn judge_wrong_missing_and_malformed_answers_fail_with_the_reason() {
        let corpus = Corpus::load(workspace()).unwrap();
        let cases = [
            (
                "selftest.cancellation",
                json!({ "count": 3, "sum": 1.0 }),
                "/product MISSING, /sum FAIL",
            ),
            (
                "selftest.cancellation",
                json!({ "count": 3, "sum": null, "product": -1e32 }),
                "the output is not in the canonical form",
            ),
            ("selftest.single", json!(2.5), "the output is not a table"),
            (
                "selftest.other",
                json!({ "count": 1 }),
                "no such item in BASE's self-test corpus",
            ),
        ];
        for (id, output, reason) in cases {
            assert_eq!(
                corpus.judge(id, &output),
                Judged::Fail(reason.to_owned()),
                "{id} {output}"
            );
        }
    }

    #[test]
    fn load_rejects_a_bad_empty_or_repeating_inventory_or_a_missing_expected_output() {
        let cases = [
            (
                "schema = \"selftest.v1\"\nitems = [\"../x\"]\n",
                "bad self-test item name",
            ),
            (
                "schema = \"selftest.v1\"\nitems = [\"absent\"]\n",
                "expected/absent.json",
            ),
            ("schema = \"selftest.v2\"\nitems = []\n", "inventory.toml"),
            ("schema = \"selftest.v1\"\nitems = []\n", "lists no item"),
            (
                "schema = \"selftest.v1\"\nitems = [\"single\", \"thirds\", \"single\"]\n",
                "lists \"single\" twice",
            ),
        ];
        for (inventory, expected) in cases {
            let tmp = scratch("corpus-bad");
            for (path, text) in corpus_files() {
                let path = tmp.path().join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, text).unwrap();
            }
            fs::write(tmp.path().join(DIR).join("inventory.toml"), inventory).unwrap();
            let err = Corpus::load(tmp.path()).unwrap_err();
            assert!(format!("{err:#}").contains(expected), "{err:#}");
        }
    }
}

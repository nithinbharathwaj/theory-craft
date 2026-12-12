//! The L4 side of the synthetic repository (docs/design/crosscheck.md §9.6, §14.4): one active
//! fixture in one slice, the default tolerance, a pin and its game data, the fixture's goldens,
//! and the baseline of a healthy candidate.

use std::fmt;
use std::path::Path;
use std::str::FromStr;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

/// The fixture's id.
const FIXTURE: &str = "probe";

/// The fixture's player `Life`, in its golden and in a healthy answer.
const LIFE: f64 = 10.0;

/// The fixture's golden output.
pub const GOLDEN: &str = "tests/crosscheck/golden/L4/probe/golden.json";

/// The scoring policy.
pub const TOLERANCE: &str = "tests/crosscheck/tolerance.toml";

/// The committed L4 baseline.
pub const BASELINE: &str = "tests/crosscheck/baseline/oracle/L4.tsv";

/// The one file of the game data.
pub const DATA_FILE: &str = "data/pob-01234567/x.1.json";

/// The golden output with player `Life` = `life`.
#[must_use]
pub fn golden(life: f64) -> String {
    json!({
        "schema": "golden-build.v1",
        "actors": { "player": { "output": { "/Life": life } }, "minion": null },
    })
    .to_string()
}

/// The baseline in which the fixture's `/Life` record has `life` and its setup-mods record
/// passes.
#[must_use]
pub fn baseline(life: &str) -> String {
    format!(
        "mode\tlevel\titem\tactor\tassertion\tstatus\n\
         oracle\tL4\t{FIXTURE}\tplayer\t/Life\t{life}\n\
         oracle\tL4\t{FIXTURE}\tplayer\tsetup-mods\tPASS\n"
    )
}

/// Every file of the L4 side, as `(path, text)`.
#[must_use]
pub fn files() -> Vec<(&'static str, String)> {
    let empty = r#"{"layers":[{"mods":{"$t":"empty"}}]}"#;
    vec![
        (
            "tests/crosscheck/fixtures-inventory/fixtures.toml",
            format!(
                "schema = \"fixtures.v1\"\n[[fixture]]\nid = \"{FIXTURE}\"\nlevel = \"L4\"\nstatus = \"active\"\n"
            ),
        ),
        (
            "tests/crosscheck/fixtures-inventory/slices/probe.toml",
            format!(
                "schema = \"slice.v1\"\nname = \"probe\"\nmode = [\"oracle\"]\nfixtures = [\"{FIXTURE}\"]\n\
                 actors = [\"player\"]\nkeys = [\"/Life\"]\nsetup_mods = true\n"
            ),
        ),
        (
            TOLERANCE,
            "schema = \"tolerance.v1\"\n[default]\nulps = 4\n".to_owned(),
        ),
        (
            "harness/pob.lock.toml",
            "commit = \"0123456789abcdef0123456789abcdef01234567\"\n".to_owned(),
        ),
        (
            "data/pob-01234567/manifest.json",
            r#"{"files":[{"path":"x.1.json"}]}"#.to_owned(),
        ),
        (DATA_FILE, "[1]".to_owned()),
        (
            "tests/crosscheck/golden/L4/probe/build.xml",
            "<PathOfBuilding2/>".to_owned(),
        ),
        (GOLDEN, golden(LIFE)),
        (
            "tests/crosscheck/golden/L4/probe/mods.json",
            format!(
                r#"{{"actors":{{"enemy":{empty},"player":{empty}}},"schema":"golden-mods.v1"}}"#
            ),
        ),
        (BASELINE, baseline("PASS")),
    ]
}

/// How the probe candidate answers L4 requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answers {
    /// The golden player `Life`.
    Healthy,
    /// `Life` one more than the golden.
    Flip,
    /// The golden `Life` in the `regression` run, one more in the `proposed` run.
    ProposedOff,
    /// The golden `Life` in the `regression` run, 5 ULPs off, one more than the default
    /// tolerance allows, in the `proposed` run.
    ProposedSkewed,
    /// The `Life` of any `golden.json` among the staged inputs it was given, else 0: a candidate
    /// that tries to read the expected results at run time.
    Goldens,
}

impl Answers {
    const NAMES: [(Self, &'static str); 5] = [
        (Self::Healthy, "healthy"),
        (Self::Flip, "flip"),
        (Self::ProposedOff, "proposed-off"),
        (Self::ProposedSkewed, "proposed-skewed"),
        (Self::Goldens, "goldens"),
    ];

    /// The answer to the L4 request `id`, given the staged inputs at `inputs`: the fixture's
    /// player `Life` as these answers choose it, and empty setup mods for both actors.
    pub fn answer(self, id: &str, inputs: &Path) -> Result<Value> {
        let proposed = id.starts_with("proposed-");
        let life = match self {
            Self::Healthy => LIFE,
            Self::Flip => LIFE + 1.0,
            Self::ProposedOff if proposed => LIFE + 1.0,
            Self::ProposedSkewed if proposed => {
                f64::from_bits(LIFE.to_bits().checked_add(5).context("a finite Life")?)
            }
            Self::ProposedOff | Self::ProposedSkewed => LIFE,
            Self::Goldens => staged_golden_life(inputs)?.unwrap_or(0.0),
        };
        let empty = json!({ "layers": [{ "mods": { "$t": "empty" } }] });
        Ok(json!({
            "output": { "Life": life },
            "mods": { "enemy": empty, "player": empty },
        }))
    }
}

impl fmt::Display for Answers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = Self::NAMES
            .iter()
            .find(|(answers, _)| answers == self)
            .map_or("?", |(_, name)| name);
        f.write_str(name)
    }
}

impl FromStr for Answers {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        match Self::NAMES.iter().find(|(_, name)| *name == text) {
            Some((answers, _)) => Ok(*answers),
            None => bail!("unknown L4 answers {text:?}"),
        }
    }
}

/// The player `Life` of the first `golden.json` anywhere under `dir`, if there is one.
fn staged_golden_life(dir: &Path) -> Result<Option<f64>> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("listing {}", dir.display()))? {
        let path = entry.context("listing the inputs")?.path();
        if path.is_dir() {
            if let Some(life) = staged_golden_life(&path)? {
                return Ok(Some(life));
            }
        } else if path.file_name().is_some_and(|name| name == "golden.json") {
            let text = std::fs::read(&path).context("reading a golden")?;
            let golden: Value = serde_json::from_slice(&text).context("parsing a golden")?;
            return Ok(golden["actors"]["player"]["output"]["/Life"].as_f64());
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::scratch;

    #[test]
    fn answers_round_trip_their_names_and_read_only_staged_goldens() {
        for (answers, name) in Answers::NAMES {
            assert_eq!(name.parse::<Answers>().unwrap(), answers);
            assert_eq!(answers.to_string(), name);
        }
        assert!("other".parse::<Answers>().is_err());
        let dir = scratch("probe-l4-goldens");
        let life = |answers: Answers, id| {
            answers.answer(id, dir.path()).unwrap()["output"]["Life"].as_f64()
        };
        assert_eq!(life(Answers::Goldens, "regression-0"), Some(0.0));
        assert_eq!(life(Answers::ProposedOff, "regression-0"), Some(LIFE));
        assert_eq!(life(Answers::ProposedOff, "proposed-0"), Some(LIFE + 1.0));
        let skewed = f64::from_bits(LIFE.to_bits() + 5);
        assert_eq!(life(Answers::ProposedSkewed, "regression-0"), Some(LIFE));
        assert_eq!(life(Answers::ProposedSkewed, "proposed-0"), Some(skewed));
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/b/golden.json"), golden(7.0)).unwrap();
        assert_eq!(life(Answers::Goldens, "regression-0"), Some(7.0));
    }
}

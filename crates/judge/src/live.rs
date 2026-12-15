//! `live.json`: the verdicts of one live-mode run (docs/design/crosscheck.md §11, §14.6), written
//! by the credential-free job that runs the oracle and read, as untrusted data, by the job that
//! files the drift issue.

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::driver::{check_hex, check_id};

/// The verdicts of a live-mode run over a commit's active L4 fixtures, at a pin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LiveReport {
    schema: Schema,
    /// The commit whose fixtures and goldens were checked, 40 lowercase hex digits.
    pub commit: String,
    /// The PoB pin the oracle ran at.
    pub pob: Pin,
    /// One verdict per fixture, by id in byte order.
    pub fixtures: Vec<Fixture>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Schema {
    #[serde(rename = "live-report.v1")]
    V1,
}

/// The PoB pin as `harness/pob.lock.toml` names it: the commit and the image.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    /// The PoB commit, 40 lowercase hex digits.
    pub commit: String,
    /// The container image's digest, `sha256:` and 64 lowercase hex digits.
    pub image: String,
}

/// The verdict on one fixture.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "FixtureJson", into = "FixtureJson")]
pub struct Fixture {
    /// The fixture id.
    pub id: String,
    /// How the live build compares with the goldens.
    pub verdict: Verdict,
}

/// How a fixture's live build compares with its committed goldens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every golden file is the oracle's, byte for byte.
    Match,
    /// These golden files differ from the oracle's, or are missing: at least one, each once, in
    /// [`GoldenFile`] order.
    Drift(Vec<GoldenFile>),
    /// The oracle answered with an error.
    Refused,
    /// The oracle failed the request on every container it was tried on.
    Failed,
}

/// A fixture as `live.json` holds it: `files` only, and always, for a drift.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FixtureJson {
    id: String,
    verdict: VerdictName,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    files: Option<Vec<GoldenFile>>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum VerdictName {
    Match,
    Drift,
    Refused,
    Failed,
}

impl From<Fixture> for FixtureJson {
    fn from(fixture: Fixture) -> Self {
        let (verdict, files) = match fixture.verdict {
            Verdict::Match => (VerdictName::Match, None),
            Verdict::Drift(files) => (VerdictName::Drift, Some(files)),
            Verdict::Refused => (VerdictName::Refused, None),
            Verdict::Failed => (VerdictName::Failed, None),
        };
        Self {
            id: fixture.id,
            verdict,
            files,
        }
    }
}

impl TryFrom<FixtureJson> for Fixture {
    type Error = String;

    fn try_from(json: FixtureJson) -> Result<Self, String> {
        let verdict = match (json.verdict, json.files) {
            (VerdictName::Match, None) => Verdict::Match,
            (VerdictName::Drift, Some(files)) => Verdict::Drift(files),
            (VerdictName::Refused, None) => Verdict::Refused,
            (VerdictName::Failed, None) => Verdict::Failed,
            _ => return Err("files are given for a drift, and only for a drift".to_owned()),
        };
        Ok(Self {
            id: json.id,
            verdict,
        })
    }
}

/// A golden file live mode compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum GoldenFile {
    /// `build.xml`.
    #[serde(rename = "build.xml")]
    BuildXml,
    /// `golden.json`.
    #[serde(rename = "golden.json")]
    Golden,
    /// `mods.json`.
    #[serde(rename = "mods.json")]
    Mods,
}

impl GoldenFile {
    /// Every golden file, in order.
    pub const ALL: [Self; 3] = [Self::BuildXml, Self::Golden, Self::Mods];

    /// The file name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::BuildXml => "build.xml",
            Self::Golden => "golden.json",
            Self::Mods => "mods.json",
        }
    }
}

impl LiveReport {
    /// A report of `commit` at `pob`, with the verdicts in `fixtures`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] for anything [`LiveReport::parse`] would reject.
    pub fn new(commit: &str, pob: Pin, fixtures: Vec<Fixture>) -> Result<Self, Error> {
        let report = Self {
            schema: Schema::V1,
            commit: commit.to_owned(),
            pob,
            fixtures,
        };
        report.check()?;
        Ok(report)
    }

    /// The report a `live.json` holds: `live-report.v1`, no unknown field, hex commits, an image
    /// by digest, valid fixture ids in strictly increasing byte order, and every drift naming at
    /// least one file, each once, in order.
    ///
    /// # Errors
    ///
    /// [`Error::Schema`] for text that does not parse as `live-report.v1`, [`Error::Invalid`] for
    /// a field outside its form.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let report: Self = serde_json::from_str(text).map_err(|source| Error::Schema {
            what: "live.json",
            source: Box::new(source),
        })?;
        report.check()?;
        Ok(report)
    }

    fn check(&self) -> Result<(), Error> {
        check_hex("commit", &self.commit, 40)?;
        check_hex("pob commit", &self.pob.commit, 40)?;
        let digest = self.pob.image.strip_prefix("sha256:").unwrap_or_default();
        check_hex("pob image digest", digest, 64)?;
        let mut last: Option<&str> = None;
        for fixture in &self.fixtures {
            check_id("fixture id", &fixture.id)?;
            if last.is_some_and(|last| last >= fixture.id.as_str()) {
                return Err(Error::invalid("fixture order", &fixture.id));
            }
            last = Some(&fixture.id);
            if let Verdict::Drift(files) = &fixture.verdict
                && (files.is_empty() || !files.is_sorted_by(|a, b| a < b))
            {
                return Err(Error::invalid("drift files", &fixture.id));
            }
        }
        Ok(())
    }

    /// The report as one line of JSON, ending in a line feed.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "the report holds only strings and sequences of them"
    )]
    pub fn to_json(&self) -> String {
        // INVARIANT: strings, sequences and structs of them always serialize.
        let mut line = serde_json::to_string(self).expect("the report serializes");
        line.push('\n');
        line
    }

    /// The fixtures whose verdict is not [`Verdict::Match`].
    pub fn differing(&self) -> impl Iterator<Item = &Fixture> {
        self.fixtures.iter().filter(|f| f.verdict != Verdict::Match)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn pin() -> Pin {
        Pin {
            commit: "a".repeat(40),
            image: format!("sha256:{}", "b".repeat(64)),
        }
    }

    fn fixture(id: &str, verdict: Verdict) -> Fixture {
        Fixture {
            id: id.to_owned(),
            verdict,
        }
    }

    fn report() -> LiveReport {
        let drift = Verdict::Drift(vec![GoldenFile::BuildXml, GoldenFile::Mods]);
        let fixtures = vec![
            fixture("a-l1", Verdict::Match),
            fixture("b-l1", drift),
            fixture("c-l1", Verdict::Refused),
            fixture("d-l1", Verdict::Failed),
        ];
        LiveReport::new(COMMIT, pin(), fixtures).unwrap()
    }

    #[test]
    fn a_report_round_trips_through_its_json_line() {
        let report = report();
        let line = report.to_json();
        assert!(
            line.ends_with("}\n") && line.matches('\n').count() == 1,
            "{line}"
        );
        assert!(
            line.starts_with(r#"{"schema":"live-report.v1","commit":"0123"#),
            "{line}"
        );
        assert!(
            line.contains(r#"{"id":"b-l1","verdict":"drift","files":["build.xml","mods.json"]}"#),
            "{line}"
        );
        assert_eq!(LiveReport::parse(&line).unwrap(), report);
    }

    #[test]
    fn differing_lists_every_fixture_but_the_matches() {
        let report = report();
        let ids: Vec<&str> = report.differing().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["b-l1", "c-l1", "d-l1"]);
    }

    /// The line of [`report`] with `from` replaced by `to`.
    fn edited(from: &str, to: &str) -> Result<LiveReport, Error> {
        let line = report().to_json();
        assert!(line.contains(from), "{from}");
        LiveReport::parse(&line.replacen(from, to, 1))
    }

    #[test]
    fn parse_rejects_unknown_fields_schemas_and_verdicts() {
        for (from, to) in [
            (
                r#""schema":"live-report.v1""#,
                r#""schema":"live-report.v2""#,
            ),
            (r#""commit":"#, r#""extra":1,"commit":"#),
            (r#""verdict":"refused""#, r#""verdict":"skipped""#),
            (
                r#""verdict":"refused""#,
                r#""verdict":"refused","error":"x""#,
            ),
            (
                r#""verdict":"refused""#,
                r#""verdict":"refused","files":["mods.json"]"#,
            ),
            (
                r#""verdict":"drift","files":["build.xml","mods.json"]"#,
                r#""verdict":"drift""#,
            ),
            (
                r#""files":["build.xml","mods.json"]"#,
                r#""files":["trace.json"]"#,
            ),
        ] {
            assert!(
                matches!(edited(from, to), Err(Error::Schema { .. })),
                "{to}"
            );
        }
    }

    #[test]
    fn parse_rejects_fields_outside_their_form() {
        let image = format!("sha256:{}", "b".repeat(64));
        for (from, to) in [
            (COMMIT, "0123"),
            (&"a".repeat(40)[..], "A"),
            (image.as_str(), "latest"),
            (r#""id":"a-l1""#, r#""id":"../x""#),
            (r#""id":"a-l1""#, r#""id":"c-l1""#),
            (r#""id":"b-l1""#, r#""id":"a-l1""#),
            (r#""files":["build.xml","mods.json"]"#, r#""files":[]"#),
            (
                r#""files":["build.xml","mods.json"]"#,
                r#""files":["mods.json","build.xml"]"#,
            ),
            (
                r#""files":["build.xml","mods.json"]"#,
                r#""files":["mods.json","mods.json"]"#,
            ),
        ] {
            assert!(
                matches!(edited(from, to), Err(Error::Invalid { .. })),
                "{to}"
            );
        }
    }

    #[test]
    fn new_rejects_what_parse_rejects() {
        let unsorted = vec![fixture("b", Verdict::Match), fixture("a", Verdict::Match)];
        assert!(LiveReport::new(COMMIT, pin(), unsorted).is_err());
        assert!(LiveReport::new("abc", pin(), Vec::new()).is_err());
    }
}

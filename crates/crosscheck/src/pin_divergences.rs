//! `tests/crosscheck/meta/pin_divergences.toml`: what each stage and parser test measures to
//! differ from PoB at the pin, and the tallies it pins, so a pin bump re-measures them in one file.

use std::collections::{BTreeMap, BTreeSet, btree_map};
use std::fmt;
use std::fs;
use std::path::Path;

use serde::Deserialize;

use crate::Error;

/// The file, from the repository root.
pub const PATH: &str = "tests/crosscheck/meta/pin_divergences.toml";

const SCHEMA: &str = "pin-divergences.v1";

/// The pin divergences of every check, measured at one PoB commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinDivergences {
    pob_commit: String,
    checks: BTreeMap<String, Check>,
}

/// One check's pin divergences: the ids it finds differing from PoB, and its pinned tallies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    owner: String,
    diverging: BTreeMap<String, String>,
    counts: BTreeMap<String, u64>,
}

/// How a measurement differs from a [`Check`]. Empty when they agree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drift {
    /// Listed ids that no longer diverge.
    pub stale: Vec<String>,
    /// Diverging ids that are not listed.
    pub unlisted: Vec<String>,
    /// Ids measured more than once, which a test must tell apart.
    pub repeated: Vec<String>,
    /// Each tally whose measured value is not the listed one: its name, the listed value and the
    /// measured value, `None` where one side lacks it.
    pub counts: Vec<(String, Option<u64>, Option<u64>)>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    schema: String,
    pob_commit: String,
    #[serde(default)]
    check: Vec<RawCheck>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCheck {
    name: String,
    owner: String,
    #[serde(default)]
    diverging: Vec<RawEntry>,
    #[serde(default)]
    counts: BTreeMap<String, u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    id: String,
    reason: String,
}

impl PinDivergences {
    /// Reads [`PATH`] of the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the file does not read; otherwise as [`Self::from_toml`].
    pub fn load(root: &Path) -> Result<Self, Error> {
        let text = fs::read_to_string(root.join(PATH))
            .map_err(|source| Error::io(format!("read {PATH}"), source))?;
        Self::from_toml(&text)
    }

    /// Parses the file's text.
    ///
    /// # Errors
    ///
    /// [`Error::Schema`] when `text` is not of the file's shape; [`Error::Invalid`] for a check
    /// listed twice, an id listed twice in one check, or an empty name, owner, id or reason.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        let schema_error = |source: Box<dyn std::error::Error + Send + Sync>| Error::Schema {
            what: "pin_divergences.toml",
            source,
        };
        let file: File = toml::from_str(text).map_err(|e| schema_error(e.into()))?;
        if file.schema != SCHEMA {
            return Err(schema_error(format!("schema {:?}", file.schema).into()));
        }
        let mut checks = BTreeMap::new();
        for raw in file.check {
            if raw.name.trim().is_empty() || raw.owner.trim().is_empty() {
                return Err(Error::invalid("pin divergence check name", &raw.name));
            }
            let mut diverging = BTreeMap::new();
            for entry in raw.diverging {
                if entry.id.trim().is_empty() || entry.reason.trim().is_empty() {
                    return Err(Error::invalid("pin divergence entry", &raw.name));
                }
                match diverging.entry(entry.id) {
                    btree_map::Entry::Occupied(listed) => {
                        return Err(Error::invalid("pin divergence entry", listed.key()));
                    }
                    btree_map::Entry::Vacant(slot) => {
                        slot.insert(entry.reason);
                    }
                }
            }
            let check = Check {
                owner: raw.owner,
                diverging,
                counts: raw.counts,
            };
            if checks.insert(raw.name.clone(), check).is_some() {
                return Err(Error::invalid("pin divergence check name", &raw.name));
            }
        }
        Ok(Self {
            pob_commit: file.pob_commit,
            checks,
        })
    }

    /// The PoB commit the divergences were measured at.
    #[must_use]
    pub fn pob_commit(&self) -> &str {
        &self.pob_commit
    }

    /// Each check's name and the repository path of the test that reads it.
    pub fn owners(&self) -> impl Iterator<Item = (&str, &str)> {
        (self.checks.iter()).map(|(name, check)| (name.as_str(), check.owner.as_str()))
    }

    /// Whether the test source `source` reads the check `name`: it calls `check("<name>")`.
    #[must_use]
    pub fn reads(source: &str, name: &str) -> bool {
        source.contains(&format!("check(\"{name}\")"))
    }

    /// The check named `name`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when the file lists no such check.
    pub fn check(&self, name: &str) -> Result<&Check, Error> {
        (self.checks.get(name)).ok_or_else(|| Error::invalid("pin divergence check", name))
    }
}

impl Check {
    /// Whether `id` is listed as diverging.
    #[must_use]
    pub fn lists(&self, id: &str) -> bool {
        self.diverging.contains_key(id)
    }

    /// Compares the ids a test measured diverging with the listed ones.
    ///
    /// # Errors
    ///
    /// The [`Drift`] when a listed id no longer diverges, an unlisted one does, or an id is
    /// measured twice.
    pub fn verify<I>(&self, diverging: I) -> Result<(), Drift>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let mut measured = BTreeSet::new();
        let mut repeated = BTreeSet::new();
        for id in diverging {
            let id = id.as_ref();
            if !measured.insert(id.to_owned()) {
                repeated.insert(id.to_owned());
            }
        }
        let drift = Drift {
            repeated: repeated.into_iter().collect(),
            stale: (self.diverging.keys())
                .filter(|id| !measured.contains(*id))
                .cloned()
                .collect(),
            unlisted: (measured.into_iter())
                .filter(|id| !self.diverging.contains_key(id))
                .collect(),
            counts: Vec::new(),
        };
        drift.into_result()
    }

    /// Compares the tallies a test measured, by name, with the listed ones; every listed tally
    /// must be measured.
    ///
    /// # Errors
    ///
    /// The [`Drift`] when a tally differs, or is measured or listed only.
    pub fn verify_counts(&self, measured: &[(&str, u64)]) -> Result<(), Drift> {
        let measured: BTreeMap<&str, u64> = measured.iter().copied().collect();
        let names: BTreeSet<&str> = (self.counts.keys().map(String::as_str))
            .chain(measured.keys().copied())
            .collect();
        let counts = (names.into_iter())
            .map(|name| {
                (
                    name,
                    self.counts.get(name).copied(),
                    measured.get(name).copied(),
                )
            })
            .filter(|(_, listed, measured)| listed != measured)
            .map(|(name, listed, measured)| (name.to_owned(), listed, measured))
            .collect();
        Drift {
            counts,
            ..Drift::default()
        }
        .into_result()
    }
}

impl Drift {
    fn into_result(self) -> Result<(), Self> {
        if self == Self::default() {
            Ok(())
        } else {
            Err(self)
        }
    }
}

impl fmt::Display for Drift {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "measurement differs from {PATH}:")?;
        for id in &self.stale {
            writeln!(f, "  listed, no longer diverges: {id}")?;
        }
        for id in &self.unlisted {
            writeln!(f, "  diverges, not listed: {id}")?;
        }
        for id in &self.repeated {
            writeln!(f, "  measured more than once: {id}")?;
        }
        for (name, listed, measured) in &self.counts {
            writeln!(
                f,
                "  count {name}: listed {listed:?}, measured {measured:?}"
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "schema = \"pin-divergences.v1\"\npob_commit = \"0123\"\n";

    fn parse(checks: &str) -> Result<PinDivergences, Error> {
        PinDivergences::from_toml(&format!("{HEAD}{checks}"))
    }

    fn known() -> PinDivergences {
        parse(
            "[[check]]\nname = \"a\"\nowner = \"t/a.rs\"\n\
             diverging = [{ id = \"x\", reason = \"r\" }, { id = \"y\", reason = \"r\" }]\n\
             counts = { passed = 3, blocked = 1 }\n\
             [[check]]\nname = \"b\"\nowner = \"t/b.rs\"\n",
        )
        .unwrap()
    }

    #[test]
    fn from_toml_reads_the_commit_and_each_check() {
        let known = known();
        assert_eq!(known.pob_commit(), "0123");
        let a = known.check("a").unwrap();
        assert!(a.lists("x") && a.lists("y") && !a.lists("z"));
        assert_eq!(known.check("b").unwrap().verify::<[&str; 0]>([]), Ok(()));
        let owners: Vec<_> = known.owners().collect();
        assert_eq!(owners, [("a", "t/a.rs"), ("b", "t/b.rs")]);
    }

    #[test]
    fn check_rejects_an_unlisted_name() {
        assert!(matches!(
            known().check("c"),
            Err(Error::Invalid {
                field: "pin divergence check",
                ..
            })
        ));
    }

    #[test]
    fn from_toml_rejects_another_schema_and_an_unknown_field() {
        let other = "schema = \"pin-divergences.v0\"\npob_commit = \"0123\"\n";
        assert!(matches!(
            PinDivergences::from_toml(other),
            Err(Error::Schema { .. })
        ));
        let extra = parse("[[check]]\nname = \"a\"\nowner = \"t.rs\"\nblocked = []\n");
        assert!(matches!(extra, Err(Error::Schema { .. })));
        let no_reason =
            parse("[[check]]\nname = \"a\"\nowner = \"t.rs\"\ndiverging = [{ id = \"x\" }]\n");
        assert!(matches!(no_reason, Err(Error::Schema { .. })));
        let no_owner = parse("[[check]]\nname = \"a\"\n");
        assert!(matches!(no_owner, Err(Error::Schema { .. })));
    }

    #[test]
    fn from_toml_rejects_a_repeated_check_or_id_and_an_empty_reason() {
        for checks in [
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\n[[check]]\nname = \"a\"\nowner = \"t.rs\"\n",
            "[[check]]\nname = \" \"\nowner = \"t.rs\"\n",
            "[[check]]\nname = \"a\"\nowner = \"\"\n",
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\n\
             diverging = [{ id = \"x\", reason = \"r\" }, { id = \"x\", reason = \"s\" }]\n",
            "[[check]]\nname = \"a\"\nowner = \"t.rs\"\ndiverging = [{ id = \"x\", reason = \" \" }]\n",
        ] {
            assert!(
                matches!(parse(checks), Err(Error::Invalid { .. })),
                "{checks}"
            );
        }
    }

    #[test]
    fn verify_accepts_exactly_the_listed_ids_in_any_order() {
        let a = known();
        let a = a.check("a").unwrap();
        assert_eq!(a.verify(["y", "x"]), Ok(()));
    }

    #[test]
    fn verify_names_an_id_measured_twice() {
        let a = known();
        let drift = a.check("a").unwrap().verify(["x", "y", "x"]).unwrap_err();
        assert_eq!(drift.repeated, ["x"]);
        assert!(drift.stale.is_empty() && drift.unlisted.is_empty());
    }

    #[test]
    fn reads_needs_the_check_call_not_only_the_name() {
        assert!(PinDivergences::reads(
            "known.check(\"a.b\").unwrap()",
            "a.b"
        ));
        assert!(!PinDivergences::reads("match name { \"a.b\" => 1 }", "a.b"));
        assert!(!PinDivergences::reads("known.check(\"a.bc\")", "a.b"));
    }

    #[test]
    fn verify_names_stale_and_unlisted_ids() {
        let a = known();
        let drift = a.check("a").unwrap().verify(["x", "z"]).unwrap_err();
        assert_eq!(drift.stale, ["y"]);
        assert_eq!(drift.unlisted, ["z"]);
        assert!(drift.counts.is_empty());
    }

    #[test]
    fn verify_counts_accepts_exactly_the_listed_tallies() {
        let a = known();
        let a = a.check("a").unwrap();
        assert_eq!(a.verify_counts(&[("blocked", 1), ("passed", 3)]), Ok(()));
    }

    #[test]
    fn verify_counts_names_a_differing_missing_or_unlisted_tally() {
        let a = known();
        let drift = (a.check("a").unwrap())
            .verify_counts(&[("passed", 4), ("extra", 0)])
            .unwrap_err();
        assert_eq!(
            drift.counts,
            [
                ("blocked".to_owned(), Some(1), None),
                ("extra".to_owned(), None, Some(0)),
                ("passed".to_owned(), Some(3), Some(4)),
            ]
        );
        assert!(drift.stale.is_empty() && drift.unlisted.is_empty() && drift.repeated.is_empty());
    }
}

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use super::Manifest;
use crate::pob::PobLock;
use crate::schema::{Schema, toml_to_json};

const MECHANICS: &str = "tests/crosscheck/meta/mechanics.toml";

/// What `cargo xtask mechanics check` finds: clean when both lists are empty.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// Mappings that match nothing, entries mapped more than once, supported mappings to an
    /// unknown mechanic, and supported mechanics' cases whose PoB output equals their control's.
    pub problems: Vec<String>,
    /// Discovered entries no mapping matches.
    pub unmapped: Vec<String>,
}

/// `mechanics.toml`, once it has passed `mechanics.v1`.
#[derive(Debug, Deserialize)]
struct MechanicsFile {
    mechanic: Vec<Mechanic>,
    #[serde(default)]
    mapping: Vec<Mapping>,
}

#[derive(Debug, Deserialize)]
struct Mechanic {
    id: String,
    cases: Vec<Case>,
}

#[derive(Debug, Deserialize)]
struct Case {
    fixture: String,
    control: String,
}

/// Discovered entries, by id or `*` pattern, and what they are.
#[derive(Debug, Deserialize)]
struct Mapping {
    entries: Vec<String>,
    #[serde(flatten)]
    status: Status,
}

/// The schema requires `issue` and `reason` of a deferral and the `reason` of a non-mechanic;
/// only the supported mechanic is checked further.
#[derive(Debug, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum Status {
    Supported { mechanic: String },
    Deferred {},
    NonMechanic {},
}

/// Checks `mechanics.toml` against the committed discovery manifest of the repository at
/// `root`: every entry must be matched by exactly one mapping, every mapping must match an
/// entry, and every case of a supported mechanic must have a PoB output unlike its control's.
///
/// # Errors
///
/// Fails if the manifest is missing, malformed or not at the pin, if `mechanics.toml` does not
/// pass `mechanics.v1`, or if a case's golden cannot be read.
pub fn check(root: &Path) -> Result<Findings> {
    let lock = PobLock::load(root)?;
    let manifest = Manifest::load(root, &lock.commit)?;
    let text =
        fs::read_to_string(root.join(MECHANICS)).with_context(|| format!("reading {MECHANICS}"))?;
    let doc = toml_to_json(toml::Value::Table(
        toml::from_str(&text).with_context(|| format!("parsing {MECHANICS}"))?,
    ))?;
    Schema::load(root, "mechanics.v1")?
        .validate(&doc)
        .context(MECHANICS)?;
    let file: MechanicsFile = serde_json::from_value(doc).context(MECHANICS)?;
    evaluate(&manifest.entries(), &file, |case| {
        player_outputs_differ(root, &case.fixture, &case.control)
    })
}

/// [`check`] over `entries`, with `differ` telling whether a case's outputs differ.
fn evaluate(
    entries: &[String],
    file: &MechanicsFile,
    differ: impl Fn(&Case) -> Result<bool>,
) -> Result<Findings> {
    let mut findings = Findings::default();
    let mut mapped_by: Vec<Vec<usize>> = vec![Vec::new(); entries.len()];
    let mut supported = BTreeSet::new();
    for (index, mapping) in file.mapping.iter().enumerate() {
        for pattern in &mapping.entries {
            let exact = entries.contains(pattern);
            let mut matched = false;
            for (entry, by) in entries.iter().zip(&mut mapped_by) {
                if if exact {
                    entry == pattern
                } else {
                    glob(pattern, entry)
                } {
                    matched = true;
                    if by.last() != Some(&index) {
                        by.push(index);
                    }
                }
            }
            if !matched {
                findings
                    .problems
                    .push(format!("mapping {index}: {pattern} matches no entry"));
            }
        }
        if let Status::Supported { mechanic } = &mapping.status {
            supported.insert(mechanic.as_str());
        }
    }
    for (entry, by) in entries.iter().zip(&mapped_by) {
        match by.as_slice() {
            [] => findings.unmapped.push(entry.clone()),
            [_] => {}
            many => findings
                .problems
                .push(format!("{entry} is mapped by mappings {many:?}")),
        }
    }
    let mechanics: BTreeMap<&str, &Mechanic> = file
        .mechanic
        .iter()
        .map(|mechanic| (mechanic.id.as_str(), mechanic))
        .collect();
    for id in supported {
        let Some(mechanic) = mechanics.get(id) else {
            findings
                .problems
                .push(format!("supported mechanic {id} is not in {MECHANICS}"));
            continue;
        };
        for case in &mechanic.cases {
            if !differ(case)? {
                findings.problems.push(format!(
                    "{id}: {} and its control {} have the same output",
                    case.fixture, case.control
                ));
            }
        }
    }
    Ok(findings)
}

/// Whether `text` matches `pattern`, where each `*` stands for any run of characters.
fn glob(pattern: &str, text: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = text.strip_prefix(first) else {
        return false;
    };
    let parts: Vec<&str> = parts.collect();
    let Some((last, middle)) = parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        let Some(after) = rest.find(part).and_then(|at| rest.get(at + part.len()..)) else {
            return false;
        };
        rest = after;
    }
    rest.ends_with(last)
}

/// Whether the player's output in the committed L4 golden of `fixture` differs from that of
/// `control`.
///
/// # Errors
///
/// Fails if either golden cannot be read or has no player output.
pub fn player_outputs_differ(root: &Path, fixture: &str, control: &str) -> Result<bool> {
    let output = |id: &str| -> Result<Value> {
        let path = root.join(format!("tests/crosscheck/golden/L4/{id}/golden.json"));
        let bytes = fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
        let mut golden: Value = serde_json::from_slice(&bytes)
            .with_context(|| format!("parsing {}", path.display()))?;
        let output = golden["actors"]["player"]["output"].take();
        output
            .is_object()
            .then_some(output)
            .with_context(|| format!("{id} has no player output"))
    };
    Ok(output(fixture)? != output(control)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(toml: &str) -> MechanicsFile {
        let doc = toml_to_json(toml::Value::Table(toml::from_str(toml).unwrap())).unwrap();
        serde_json::from_value(doc).unwrap()
    }

    const MECHANIC: &str = "[[mechanic]]\nid = \"life.base\"\n\
                            cases = [{ fixture = \"a\", control = \"b\" }]\n";

    fn entries() -> Vec<String> {
        ["flag:Onslaught", "flag:Blind", "output_writer:/Life"]
            .map(str::to_owned)
            .to_vec()
    }

    fn run(mappings: &str, differ: bool) -> Findings {
        let file = file(&format!("{MECHANIC}{mappings}"));
        evaluate(&entries(), &file, |_| Ok(differ)).unwrap()
    }

    #[test]
    fn evaluate_accepts_each_entry_mapped_once_by_id_or_pattern() {
        let findings = run(
            "[[mapping]]\nentries = [\"flag:*\"]\nstatus = \"deferred\"\n\
             issue = \"M5-02\"\nreason = \"buffs\"\n\
             [[mapping]]\nentries = [\"output_writer:/Life\"]\nstatus = \"supported\"\n\
             mechanic = \"life.base\"\n",
            true,
        );
        assert_eq!(findings, Findings::default());
    }

    #[test]
    fn evaluate_lists_unmapped_entries() {
        let findings = run(
            "[[mapping]]\nentries = [\"flag:Blind\"]\nstatus = \"non_mechanic\"\n\
             reason = \"display only\"\n",
            true,
        );
        assert!(findings.problems.is_empty(), "{findings:?}");
        assert_eq!(findings.unmapped, ["flag:Onslaught", "output_writer:/Life"]);
    }

    #[test]
    fn evaluate_reports_entries_mapped_twice_and_patterns_matching_nothing() {
        let findings = run(
            "[[mapping]]\nentries = [\"flag:*\", \"flag:Blind\", \"skill_type:*\"]\n\
             status = \"non_mechanic\"\nreason = \"r\"\n\
             [[mapping]]\nentries = [\"flag:O*\", \"output_writer:*\"]\n\
             status = \"non_mechanic\"\nreason = \"r\"\n",
            true,
        );
        assert_eq!(
            findings.problems,
            [
                "mapping 0: skill_type:* matches no entry",
                "flag:Onslaught is mapped by mappings [0, 1]"
            ]
        );
        assert!(findings.unmapped.is_empty());
    }

    #[test]
    fn evaluate_reports_unknown_and_non_discriminating_supported_mechanics() {
        let unknown = run(
            "[[mapping]]\nentries = [\"flag:*\", \"output_writer:*\"]\n\
             status = \"supported\"\nmechanic = \"life.inc\"\n",
            true,
        );
        assert_eq!(
            unknown.problems,
            [format!("supported mechanic life.inc is not in {MECHANICS}")]
        );
        let same = run(
            "[[mapping]]\nentries = [\"*\"]\nstatus = \"supported\"\nmechanic = \"life.base\"\n",
            false,
        );
        assert_eq!(
            same.problems,
            ["life.base: a and its control b have the same output"]
        );
    }

    #[test]
    fn evaluate_maps_a_pattern_equal_to_an_entry_id_to_that_entry_only() {
        let entries = [
            "dynamic_flag:*Can*",
            "dynamic_flag:*CanStack",
            "dynamic_flag:Can*",
        ]
        .map(str::to_owned);
        let file = file(&format!(
            "{MECHANIC}[[mapping]]\nentries = [\"dynamic_flag:*Can*\"]\n\
             status = \"non_mechanic\"\nreason = \"r\"\n"
        ));
        let findings = evaluate(&entries, &file, |_| Ok(true)).unwrap();
        assert!(findings.problems.is_empty(), "{findings:?}");
        assert_eq!(
            findings.unmapped,
            ["dynamic_flag:*CanStack", "dynamic_flag:Can*"]
        );
    }

    #[test]
    fn glob_matches_literal_text_and_any_run_at_each_star() {
        for (pattern, text, want) in [
            ("flag:Blind", "flag:Blind", true),
            ("flag:Blind", "flag:Blinded", false),
            ("flag:*", "flag:", true),
            ("flag:*", "flags:x", false),
            ("*Charges*", "output_writer:/FrenzyChargesMax", true),
            ("*Max", "output_writer:/FrenzyChargesMax", true),
            ("*Max", "output_writer:/MaxLife", false),
            ("a*b*b", "ab", false),
            ("a*b*b", "abb", true),
            ("a**c", "ac", true),
        ] {
            assert_eq!(glob(pattern, text), want, "{pattern} {text}");
        }
    }

    #[test]
    fn player_outputs_differ_compares_committed_goldens() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        assert!(player_outputs_differ(&root, "empty-witch-l50", "empty-witch-l1").unwrap());
        assert!(!player_outputs_differ(&root, "empty-witch-l1", "empty-witch-l1").unwrap());
        assert!(player_outputs_differ(&root, "no-such-fixture", "empty-witch-l1").is_err());
    }

    #[test]
    fn mechanics_v1_requires_exactly_the_fields_of_each_status() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let schema = Schema::load(&root, "mechanics.v1").unwrap();
        let doc = |mapping: &str| {
            let text = format!(
                "schema = \"mechanics.v1\"\n[[mechanic]]\nid = \"life.base\"\n\
                 description = \"d\"\ntask = \"M1-17\"\n\
                 cases = [{{ fixture = \"a\", control = \"b\" }}]\n\
                 [[mapping]]\n{mapping}"
            );
            toml_to_json(toml::Value::Table(toml::from_str(&text).unwrap())).unwrap()
        };
        for valid in [
            "entries = [\"flag:A\"]\nstatus = \"supported\"\nmechanic = \"life.base\"",
            "entries = [\"*\"]\nstatus = \"deferred\"\nissue = \"#12\"\nreason = \"r\"",
            "entries = [\"output_writer:/*\"]\nstatus = \"deferred\"\nissue = \"M5-10\"\nreason = \"r\"",
            "entries = [\"skill_type:AND\"]\nstatus = \"non_mechanic\"\nreason = \"r\"",
        ] {
            schema.validate(&doc(valid)).unwrap();
        }
        for invalid in [
            "entries = [\"flag:A\"]\nstatus = \"supported\"",
            "entries = [\"flag:A\"]\nstatus = \"supported\"\nmechanic = \"life.base\"\nreason = \"r\"",
            "entries = [\"flag:A\"]\nstatus = \"deferred\"\nreason = \"r\"",
            "entries = [\"flag:A\"]\nstatus = \"deferred\"\nissue = \"soon\"\nreason = \"r\"",
            "entries = [\"flag:A\"]\nstatus = \"non_mechanic\"",
            "entries = [\"flag:A\"]\nstatus = \"non_mechanic\"\nreason = \"\"",
            "entries = [\"flag:A\"]\nstatus = \"unknown\"\nreason = \"r\"",
            "entries = [\"flags:A\"]\nstatus = \"non_mechanic\"\nreason = \"r\"",
            "entries = [\"flag:\"]\nstatus = \"non_mechanic\"\nreason = \"r\"",
            "entries = []\nstatus = \"non_mechanic\"\nreason = \"r\"",
            "entries = [\"flag:A\"]\nstatus = \"non_mechanic\"\nreason = \"r\"\nnote = \"n\"",
        ] {
            assert!(schema.validate(&doc(invalid)).is_err(), "{invalid}");
        }
    }

    /// The number of unmapped entries, which may only go down until M5 makes it 0.
    const UNMAPPED_CEILING: usize = 2883;

    fn at_pin(test: &str, body: fn()) {
        let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
        if let Err(drift) = known.run(&format!("{}::{test}", file!()), body) {
            panic!("{drift}");
        }
    }

    #[test]
    fn committed_mapping_has_no_problems_and_unmapped_entries_only_go_down() {
        at_pin(
            "committed_mapping_has_no_problems_and_unmapped_entries_only_go_down",
            committed_mapping_has_no_problems_and_unmapped_entries_only_go_down_at_pin,
        );
    }

    fn committed_mapping_has_no_problems_and_unmapped_entries_only_go_down_at_pin() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let findings = check(&root).unwrap();
        assert!(findings.problems.is_empty(), "{:?}", findings.problems);
        let unmapped = findings.unmapped.len();
        assert!(
            unmapped <= UNMAPPED_CEILING,
            "{unmapped} unmapped entries, above the ceiling of {UNMAPPED_CEILING}; map the new \
             entries (`cargo xtask mechanics check` lists them)"
        );
        assert!(
            unmapped >= UNMAPPED_CEILING,
            "{unmapped} unmapped entries, below the ceiling of {UNMAPPED_CEILING}; lower \
             UNMAPPED_CEILING to {unmapped}"
        );
    }
}

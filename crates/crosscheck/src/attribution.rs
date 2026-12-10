//! Attribution of a failing fixture to a stage boundary, by matching PoB's capture instances with
//! our checkpoint instances through `meta/checkpoint_map.toml` (docs/design/crosscheck.md §7.1,
//! §7.3).
//!
//! Instances are matched per fixture, by key, never by their relative order. The walk follows
//! our schedule, the order our engine emitted its instances in. The earliest diverging pair is
//! the attribution when its boundary is `reliable` and the trace is valid; otherwise no first
//! divergence is named and every diverging pair, like a failing key no pair locates, yields
//! candidate stages instead.

mod instance;
mod map;

use std::collections::{BTreeMap, BTreeSet};

use tc_core::canon::{CanonValue, TypedPath};

use self::instance::check_occurrences;
pub use self::instance::{
    INSTANCES_CAP, Instance, InstanceKey, NAME_LEN, Name, SKILL_LEN, SkillId, parse_instances,
    parse_trace_captures,
};
pub use self::map::{Boundary, CheckpointMap, Row, Side};
use crate::Error;
use crate::compare::{Applicable, ClosedPrefixes, Scope, Verdict, at_or_under, compare};
use crate::records::Actor;
use crate::tolerance::{ConfigErrorKind, Level, Tolerance};

/// Who may have written a key, for candidate stages when no mapped instance locates it. Actors
/// share path names, so every entry names its actor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owners {
    /// Each stage's declared output families: the actor and the path prefix each covers.
    pub writes: BTreeMap<Name, Vec<(Actor, TypedPath)>>,
    /// PoB's observed writers of each actor's key, in first-write order (`meta/writers.toml`).
    /// Untrusted text.
    pub pob_writers: BTreeMap<(Actor, TypedPath), Vec<String>>,
}

impl Owners {
    fn candidates(&self, actor: Actor, path: &TypedPath) -> Candidates {
        let stages = self
            .writes
            .iter()
            .filter(|(_, families)| {
                (families.iter())
                    .any(|(owner, family)| *owner == actor && at_or_under(path, family))
            })
            .map(|(stage, _)| stage.clone())
            .collect();
        Candidates {
            actor,
            path: path.clone(),
            stages,
            pob_writers: (self.pob_writers.get(&(actor, path.clone())))
                .cloned()
                .unwrap_or_default(),
        }
    }
}

/// Whether a fixture's trace is valid: its `trace-valid` record passes (crosscheck §7.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trace {
    /// The traced run reproduces the untraced goldens.
    #[default]
    Valid,
    /// It does not: no first divergence is named, and the attribution is untrusted.
    Invalid,
}

/// What one fixture's attribution reads.
#[derive(Clone, Copy, Debug)]
pub struct FixtureRun<'a> {
    /// The fixture's level, which selects the tolerance overrides.
    pub level: Level,
    /// The slice's actors: pairs of other actors are not compared.
    pub actors: &'a [Actor],
    /// The slice's `keys`: compared within tolerance at each instance that has them.
    pub keys: &'a [TypedPath],
    /// The slice's `exact_keys`: compared exactly at each instance that has them.
    pub exact_keys: &'a [TypedPath],
    /// The actor and path of each of the fixture's failing records.
    pub failing: &'a [(Actor, TypedPath)],
    /// Whether the fixture's trace is valid.
    pub trace: Trace,
    /// PoB's capture instances, from [`parse_trace_captures`].
    pub pob: &'a [Instance],
    /// Our checkpoint instances in schedule order, from [`parse_instances`].
    pub ours: &'a [Instance],
}

/// A mapped instance pair whose applicable values diverge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Divergence {
    /// PoB's instance.
    pub pob: InstanceKey,
    /// Ours.
    pub ours: InstanceKey,
    /// The actor of our instance.
    pub actor: Actor,
    /// The row's boundary.
    pub boundary: Boundary,
    /// The row's stages: the attributed stages of a first divergence, candidates otherwise.
    pub stages: Vec<Name>,
    /// The diverging applicable paths and their verdicts.
    pub paths: BTreeMap<TypedPath, Verdict>,
}

/// Candidate stages for a failing key that no mapped instance pair locates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidates {
    /// The key's actor.
    pub actor: Actor,
    /// The key.
    pub path: TypedPath,
    /// Our stages whose declared families cover the key for its actor, by name.
    pub stages: Vec<Name>,
    /// PoB's writers of the key, in first-write order. Untrusted text.
    pub pob_writers: Vec<String>,
}

/// An applicable path at a pair that the tolerance cannot score, for example under two equally
/// specific overrides. It is reported and is not a divergence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unscored {
    /// Our instance.
    pub ours: InstanceKey,
    /// The path.
    pub path: TypedPath,
    /// Why it cannot be scored.
    pub kind: ConfigErrorKind,
}

/// The attribution of one fixture (crosscheck §7.3).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attribution {
    /// Whether the fixture's trace is valid; an invalid one makes the attribution untrusted.
    pub trace: Trace,
    /// The earliest diverging pair in schedule order, when it is reliable and the trace is valid.
    pub first: Option<Divergence>,
    /// The other diverging pairs whose stages are candidates, in schedule order: every coupled
    /// one, and every reliable one when no first divergence is named.
    pub candidates: Vec<Divergence>,
    /// Our instances that a row maps to a PoB instance the trace lacks, in schedule order.
    pub unmatched_ours: Vec<InstanceKey>,
    /// PoB instances that a row maps to an instance of ours the engine lacks, in trace order.
    pub unmatched_pob: Vec<InstanceKey>,
    /// The failing keys that diverge at no mapped pair, in actor and path order.
    pub unmapped: Vec<Candidates>,
    /// The applicable paths the tolerance could not score, in schedule order.
    pub unscored: Vec<Unscored>,
}

/// Attributes one fixture's failures through `map`, comparing values with `tolerance`, and
/// names candidate stages from `owners` for keys no mapped pair locates.
///
/// Spec: crosscheck.md §7.3.
///
/// # Errors
///
/// [`Error::Invalid`] for two instances with one key on either side, occurrences that do not
/// count 1, 2, … in order, or a path listed in both `keys` and `exact_keys`.
pub fn attribute(
    map: &CheckpointMap,
    tolerance: &Tolerance,
    owners: &Owners,
    run: &FixtureRun<'_>,
) -> Result<Attribution, Error> {
    check_occurrences(run.pob)?;
    check_occurrences(run.ours)?;
    if let Some(path) = run.keys.iter().find(|path| run.exact_keys.contains(path)) {
        return Err(Error::invalid("repeated applicable key", path.as_str()));
    }
    let pob: BTreeMap<&InstanceKey, &Instance> = run
        .pob
        .iter()
        .map(|instance| (&instance.key, instance))
        .collect();
    let mut attribution = Attribution {
        trace: run.trace,
        ..Attribution::default()
    };
    let mut named_first = run.trace == Trace::Valid;
    let mut located: BTreeSet<(Actor, TypedPath)> = BTreeSet::new();
    for ours in run.ours {
        for row in map.rows() {
            let Some(theirs) = row.ours.map(&row.pob, &ours.key) else {
                continue;
            };
            let Some(theirs) = pob.get(&theirs) else {
                if !attribution.unmatched_ours.contains(&ours.key) {
                    attribution.unmatched_ours.push(ours.key.clone());
                }
                continue;
            };
            let Some(actor) = (run.actors.iter()).find(|a| a.as_str() == ours.key.actor.as_str())
            else {
                continue;
            };
            let paths = diverging(tolerance, run, theirs, ours, &mut attribution.unscored)?;
            if paths.is_empty() {
                continue;
            }
            located.extend(paths.keys().map(|path| (*actor, path.clone())));
            let divergence = Divergence {
                pob: theirs.key.clone(),
                ours: ours.key.clone(),
                actor: *actor,
                boundary: row.boundary,
                stages: row.stages.clone(),
                paths,
            };
            match row.boundary {
                Boundary::Reliable if named_first && attribution.first.is_none() => {
                    attribution.first = Some(divergence);
                }
                Boundary::Reliable if attribution.first.is_some() => {}
                Boundary::Reliable => attribution.candidates.push(divergence),
                Boundary::Coupled => {
                    named_first &= attribution.first.is_some();
                    attribution.candidates.push(divergence);
                }
            }
        }
    }
    attribution.unmatched_pob = unmatched_pob(map, run);
    let failing: BTreeSet<&(Actor, TypedPath)> = run.failing.iter().collect();
    attribution.unmapped = failing
        .into_iter()
        .filter(|key| !located.contains(*key))
        .map(|(actor, path)| owners.candidates(*actor, path))
        .collect();
    Ok(attribution)
}

/// The PoB instances, in trace order, that a row maps to a key our instances lack.
fn unmatched_pob(map: &CheckpointMap, run: &FixtureRun<'_>) -> Vec<InstanceKey> {
    let ours: BTreeSet<&InstanceKey> = run.ours.iter().map(|instance| &instance.key).collect();
    (run.pob.iter())
        .filter(|theirs| {
            map.rows().iter().any(|row| {
                (row.pob.map(&row.ours, &theirs.key)).is_some_and(|key| !ours.contains(&key))
            })
        })
        .map(|theirs| theirs.key.clone())
        .collect()
}

/// The applicable paths PoB's instance has whose values at our instance do not pass. Each path
/// is scored on its own, so a path the tolerance cannot score goes to `unscored` and the others
/// are still compared.
fn diverging(
    tolerance: &Tolerance,
    run: &FixtureRun<'_>,
    theirs: &Instance,
    ours: &Instance,
    unscored: &mut Vec<Unscored>,
) -> Result<BTreeMap<TypedPath, Verdict>, Error> {
    let Some(expected) = &theirs.output else {
        return Ok(BTreeMap::new());
    };
    let closed = ClosedPrefixes::default();
    let mut verdicts = BTreeMap::new();
    for (paths, exact) in [(run.keys, false), (run.exact_keys, true)] {
        for (path, value) in paths.iter().filter_map(|p| expected.get_key_value(p)) {
            let text = [path.as_str()];
            let (keys, exact_keys): (&[&str], &[&str]) =
                if exact { (&[], &text) } else { (&text, &[]) };
            let applicable = Applicable::new(keys, exact_keys, &[])?;
            let scope = Scope {
                level: run.level,
                applicable: &applicable,
                closed: &closed,
            };
            let mine = (ours.output.as_ref()).and_then(|output| output.get(path));
            match compare(
                tolerance,
                &scope,
                &single(path, Some(value)),
                &single(path, mine),
            ) {
                Ok(comparison) => verdicts.extend(
                    (comparison.gate.into_iter())
                        .filter(|(_, v)| !matches!(v, Verdict::Pass | Verdict::Excluded)),
                ),
                Err(err) => unscored.push(Unscored {
                    ours: ours.key.clone(),
                    path: path.clone(),
                    kind: err.kind(),
                }),
            }
        }
    }
    Ok(verdicts)
}

/// `path` with `value`, if there is one, as the comparator reads an output.
fn single<'a>(
    path: &TypedPath,
    value: Option<&'a CanonValue>,
) -> BTreeMap<TypedPath, &'a CanonValue> {
    value
        .map(|value| (path.clone(), value))
        .into_iter()
        .collect()
}

//! `tc diff <fixture-id>`: scores an L4 fixture as the crosscheck gate does, and attributes what
//! diverges through the checkpoint map (docs/design/crosscheck.md §7.3): the first diverging
//! reliable checkpoint instance with its stages, or the candidate stages, each diverging path
//! with PoB's value, ours and PoB's writers of it from `meta/writers.toml`.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;

use serde::Deserialize;
use tc_core::RequestBudget;
use tc_core::canon::{self, CanonKey, TypedPath};
use tc_core::stats::{Hand, HandStat, OutFamily, OutStat, SkillDpsEntry};
use tc_crosscheck::attribution::{
    self, Attribution, Candidates, CheckpointMap, Divergence, FixtureRun, Instance, InstanceKey,
    Name, Owners, Trace, parse_instances, parse_trace_captures,
};
use tc_crosscheck::driver::excerpt;
use tc_crosscheck::inventory::SliceName;
use tc_crosscheck::l4::{self, Applicability, Golden, Policy, Slice};
use tc_crosscheck::records::{Actor, Assertion, ItemId, RecordKey, Status};
use tc_crosscheck::tolerance::{Level, Tolerance};
use tc_data::GameData;
use tc_engine::perform::{
    ArmourItems, Attributes, BaseDefences, Block, Charges, DamageTaken, EhpPools, EstimationStages,
    HitAvoidance, HitsToDie, KeystoneMerge, Keystones, MaximumHit, MiscBuffs, Mitigation,
    PerformStages, Pools, Resistances, Stun, TakenFromHit,
};
use tc_engine::{Stage, calculate_with, instances_json};

use crate::calc::BuildInput;
use crate::workspace::{Workspace, read_file};
use crate::{CliError, mod_source};

const SLICES: &str = "tests/crosscheck/fixtures-inventory/slices";
const META: &str = "tests/crosscheck/meta";

/// Each stage's declared output keys, by actor and path, as [`Owners::writes`] holds them.
type StageWrites = BTreeMap<Name, Vec<(Actor, TypedPath)>>;

/// One fixture's records and their attribution.
#[derive(Clone, Debug, Default)]
pub struct Diff {
    fixture: String,
    sliced: bool,
    passing: usize,
    failing: Vec<(RecordKey, Status)>,
    notes: Vec<String>,
    attribution: Option<Attribution>,
    pob: Vec<Instance>,
    ours: Vec<Instance>,
    writers: BTreeMap<(Actor, TypedPath), Vec<String>>,
}

/// What a [`Diff`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Every record passes and no mapped checkpoint instance diverges.
    Matches,
    /// A record does not pass, a mapped checkpoint instance diverges, or the candidate could not
    /// be attributed.
    Diverges,
    /// No oracle slice scores the fixture.
    NotCompared,
}

impl Diff {
    /// What the diff found.
    #[must_use]
    pub fn verdict(&self) -> Verdict {
        let Some(a) = self.attribution.as_ref().filter(|_| self.sliced) else {
            return if self.sliced {
                Verdict::Diverges
            } else {
                Verdict::NotCompared
            };
        };
        let clean = a.first.is_none() && a.candidates.is_empty() && a.unmapped.is_empty();
        if self.failing.is_empty() && clean {
            Verdict::Matches
        } else {
            Verdict::Diverges
        }
    }
}

/// Scores and attributes L4 fixture `id` of `workspace` on `data`.
///
/// # Errors
///
/// [`CliError::NoFixture`] for an id no fixture has; [`CliError::Io`] or [`CliError::Corpus`]
/// when a crosscheck file cannot be read or does not load, or the slices that list the fixture
/// disagree. A build the engine rejects or cannot calculate is reported in the diff.
pub fn run(workspace: &Workspace, data: &GameData, id: &str) -> Result<Diff, CliError> {
    let dir = workspace.fixture(id)?;
    let item: ItemId = id
        .parse()
        .map_err(|err| CliError::corpus("fixture id", err))?;
    let slices = Slices::load(workspace, id)?;
    let mut diff = Diff {
        fixture: id.to_owned(),
        sliced: !slices.actors.is_empty(),
        ..Diff::default()
    };
    if !diff.sliced {
        return Ok(diff);
    }
    let answer = crate::l4::Evaluator::default().answer(
        workspace.root(),
        &format!("{dir}/build.xml"),
        Some(&workspace.data_dir()?),
    );
    if let Err(err) = answer {
        diff.notes
            .push(format!("the candidate answers with an error: {err}"));
    }
    let records = score(
        workspace,
        &dir,
        &item,
        &slices.applicable,
        answer.as_ref().ok(),
    )?;
    let (failing, passing): (Vec<_>, Vec<_>) = records
        .into_iter()
        .partition(|(_, status)| !matches!(status, Status::Pass | Status::Skip | Status::Excluded));
    let failing_paths: Vec<(Actor, TypedPath)> = (failing.iter())
        .filter_map(|(key, _)| match &key.assertion {
            Assertion::Path(path) => Some((key.actor, path.clone())),
            _ => None,
        })
        .collect();
    diff.passing = passing.len();
    diff.failing = failing;
    let ours = match our_instances(workspace, &dir, data) {
        Ok(ours) => ours,
        Err(err) => {
            diff.notes
                .push(format!("attribution skipped: {}", err.chain()));
            return Ok(diff);
        }
    };
    let trace = workspace.read(&format!("{dir}/trace.json"))?;
    let pob = parse_trace_captures(&trace).map_err(|err| CliError::corpus("trace.json", err))?;
    let owners = Owners {
        writes: stage_writes(data)?,
        pob_writers: pob_writers(workspace)?,
    };
    let map =
        CheckpointMap::from_toml(&workspace.read_text(&format!("{META}/checkpoint_map.toml"))?)
            .map_err(|err| CliError::corpus("checkpoint_map.toml", err))?;
    let run = FixtureRun {
        level: Level::L4,
        actors: &slices.actors,
        keys: &slices.keys,
        exact_keys: &slices.exact_keys,
        failing: &failing_paths,
        trace: Trace::Valid,
        pob: &pob,
        ours: &ours,
    };
    let attribution = attribution::attribute(&map, &tolerance(workspace)?, &owners, &run)
        .map_err(|err| CliError::corpus("the attribution", err))?;
    Ok(Diff {
        attribution: Some(attribution),
        pob,
        ours,
        writers: owners.pob_writers,
        ..diff
    })
}

#[derive(Default)]
struct Slices {
    applicable: Vec<Slice>,
    actors: Vec<Actor>,
    keys: Vec<TypedPath>,
    exact_keys: Vec<TypedPath>,
}

#[derive(Deserialize)]
struct SliceKeys {
    #[serde(default)]
    fixtures: Vec<String>,
    #[serde(default)]
    actors: Vec<String>,
    #[serde(default)]
    keys: Vec<String>,
    #[serde(default)]
    exact_keys: Vec<String>,
}

impl Slices {
    fn load(workspace: &Workspace, id: &str) -> Result<Self, CliError> {
        let mut slices = Self::default();
        for name in slice_names(workspace)? {
            let text = workspace.read_text(&format!("{SLICES}/{name}.toml"))?;
            let slice_name: SliceName = name.parse().map_err(|err| CliError::corpus(&name, err))?;
            let Some(slice) =
                Slice::parse(&slice_name, &text).map_err(|err| CliError::corpus(&name, err))?
            else {
                continue;
            };
            slices.applicable.push(slice);
            let keys: SliceKeys =
                toml::from_str(&text).map_err(|err| CliError::corpus(&name, err))?;
            if keys.fixtures.iter().any(|fixture| fixture == id) {
                slices.add(&name, &keys)?;
            }
        }
        Ok(slices)
    }

    fn add(&mut self, name: &str, keys: &SliceKeys) -> Result<(), CliError> {
        let refuse = |why: String| CliError::corpus(name, why);
        for actor in &keys.actors {
            if actor != Actor::Player.as_str() {
                return Err(refuse(format!(
                    "tc diff compares only the player, not {}",
                    excerpt(actor)
                )));
            }
            push_new(&mut self.actors, Actor::Player);
        }
        let parse = |list: &[String]| -> Result<Vec<TypedPath>, CliError> {
            (list.iter())
                .map(|key| TypedPath::parse(key).map_err(|err| CliError::corpus(name, err)))
                .collect()
        };
        let (present, exact) = (parse(&keys.keys)?, parse(&keys.exact_keys)?);
        let conflict = (present.iter().find(|path| self.exact_keys.contains(path)))
            .or_else(|| exact.iter().find(|path| self.keys.contains(path)));
        if let Some(path) = conflict {
            return Err(refuse(format!(
                "{path} is exact in one slice and not in another"
            )));
        }
        present
            .into_iter()
            .for_each(|path| push_new(&mut self.keys, path));
        exact
            .into_iter()
            .for_each(|path| push_new(&mut self.exact_keys, path));
        Ok(())
    }
}

fn push_new<T: PartialEq>(list: &mut Vec<T>, item: T) {
    if !list.contains(&item) {
        list.push(item);
    }
}

fn slice_names(workspace: &Workspace) -> Result<Vec<String>, CliError> {
    let dir = workspace.path(SLICES);
    let io = |source| CliError::Io {
        path: dir.clone(),
        source,
    };
    let mut names = Vec::new();
    for entry in fs::read_dir(&dir).map_err(io)? {
        let file = entry.map_err(io)?.file_name();
        if let Some(name) = file.to_str().and_then(|f| f.strip_suffix(".toml")) {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

fn score(
    workspace: &Workspace,
    dir: &str,
    item: &ItemId,
    slices: &[Slice],
    answer: Option<&serde_json::Value>,
) -> Result<Vec<(RecordKey, Status)>, CliError> {
    let golden = Golden::parse(
        &workspace.read(&format!("{dir}/golden.json"))?,
        &workspace.read(&format!("{dir}/mods.json"))?,
    )
    .map_err(|err| CliError::corpus("the goldens", err))?;
    let applicability =
        Applicability::of(item, slices).map_err(|err| CliError::corpus("the slices", err))?;
    let outputs = workspace.read_text(tc_crosscheck::inventory::PolicyFile::Outputs.path())?;
    let closed =
        l4::closed_prefixes(&outputs).map_err(|err| CliError::corpus("outputs.toml", err))?;
    let policy = Policy {
        tolerance: &tolerance(workspace)?,
        closed: &closed,
    };
    let records = l4::score(item, &applicability, &golden, answer, policy)
        .map_err(|err| CliError::corpus("the records", err))?;
    let records = records.iter().map(|(key, status)| (key.clone(), status));
    Ok(records.collect())
}

fn tolerance(workspace: &Workspace) -> Result<Tolerance, CliError> {
    let path = tc_crosscheck::inventory::PolicyFile::Tolerance.path();
    Tolerance::from_toml(&workspace.read_text(path)?).map_err(|err| CliError::corpus(path, err))
}

/// The M1 perform stages, in schedule order.
fn perform_stages(data: &GameData) -> PerformStageSet<'_> {
    PerformStageSet {
        keystones: Keystones::new(data, mod_source(data), KeystoneMerge::Start),
        attributes: Attributes::new(data),
        keystones_after_buffs: Keystones::new(data, mod_source(data), KeystoneMerge::AfterBuffs),
        charges: Charges::new(),
        misc_buffs: MiscBuffs::new(),
        armour_items: ArmourItems,
        pools: Pools::new(data),
        resistances: Resistances::new(data),
        block: Block::new(data),
        base_defences: BaseDefences::new(),
        hit_avoidance: HitAvoidance::new(data),
        mitigation: Mitigation::new(data),
        damage_taken: DamageTaken::new(data),
        taken_from_hit: TakenFromHit::new(data),
        stun: Stun::new(data),
        ehp_pools: EhpPools::new(),
        hits_to_die: HitsToDie::new(data),
        maximum_hit: MaximumHit::new(data),
    }
}

/// The M1 perform stages of one calculation, which [`PerformStages`] borrows.
struct PerformStageSet<'d> {
    keystones: Keystones<'d>,
    attributes: Attributes<'d>,
    keystones_after_buffs: Keystones<'d>,
    charges: Charges,
    misc_buffs: MiscBuffs,
    armour_items: ArmourItems,
    pools: Pools<'d>,
    resistances: Resistances<'d>,
    block: Block<'d>,
    base_defences: BaseDefences,
    hit_avoidance: HitAvoidance<'d>,
    mitigation: Mitigation<'d>,
    damage_taken: DamageTaken<'d>,
    taken_from_hit: TakenFromHit<'d>,
    stun: Stun<'d>,
    ehp_pools: EhpPools,
    hits_to_die: HitsToDie<'d>,
    maximum_hit: MaximumHit<'d>,
}

impl PerformStageSet<'_> {
    fn slots(&self) -> PerformStages<'_> {
        PerformStages {
            keystones: &self.keystones,
            attributes: &self.attributes,
            keystones_after_buffs: &self.keystones_after_buffs,
            charges: &self.charges,
            misc_buffs: &self.misc_buffs,
            armour_items: &self.armour_items,
            pools: &self.pools,
            resistances: &self.resistances,
            block: &self.block,
            base_defences: &self.base_defences,
            hit_avoidance: &self.hit_avoidance,
            mitigation: &self.mitigation,
            estimations: EstimationStages {
                damage_taken: &self.damage_taken,
                taken_from_hit: &self.taken_from_hit,
                stun: &self.stun,
                ehp_pools: &self.ehp_pools,
                hits_to_die: &self.hits_to_die,
                maximum_hit: &self.maximum_hit,
            },
        }
    }
}

fn stage_writes(data: &GameData) -> Result<StageWrites, CliError> {
    let set = perform_stages(data);
    let perform = set.slots();
    let stages: [&dyn Stage; 16] = [
        perform.attributes,
        perform.charges,
        perform.misc_buffs,
        perform.armour_items,
        perform.pools,
        perform.resistances,
        perform.block,
        perform.base_defences,
        perform.hit_avoidance,
        perform.mitigation,
        perform.estimations.damage_taken,
        perform.estimations.taken_from_hit,
        perform.estimations.stun,
        perform.estimations.ehp_pools,
        perform.estimations.hits_to_die,
        perform.estimations.maximum_hit,
    ];
    stages
        .iter()
        .map(|stage| {
            let name: Name =
                (stage.id().name().parse()).map_err(|err| CliError::corpus("a stage id", err))?;
            let paths = stage.writes().iter().flat_map(|f| family_paths(*f));
            Ok((name, paths.map(|path| (Actor::Player, path)).collect()))
        })
        .collect()
}

/// Our checkpoint instances of the fixture, in schedule order. Every error is the candidate's.
fn our_instances(
    workspace: &Workspace,
    dir: &str,
    data: &GameData,
) -> Result<Vec<Instance>, CliError> {
    let xml = read_file(
        &workspace.path(&format!("{dir}/build.xml")),
        crate::l4::BUILD_CAP,
    )?;
    let set = perform_stages(data);
    let perform = set.slots();
    let budget = &mut RequestBudget::default();
    let build = BuildInput::Xml(xml).build(budget)?;
    let calculation =
        calculate_with(&build, data, mod_source(data), perform, budget).map_err(CliError::Calc)?;
    let json = instances_json(calculation.captures()).map_err(CliError::Calc)?;
    parse_instances(json.as_bytes()).map_err(|err| CliError::corpus("our instances", err))
}

/// The typed paths of the keys of `family`: its stats, each hand's stats, or the skill DPS list.
fn family_paths(family: OutFamily) -> Vec<TypedPath> {
    let key = |name: &str| TypedPath::default().join(&CanonKey::Str(name.to_owned()));
    let stats = (OutStat::ALL.iter())
        .filter(|stat| stat.family() == family)
        .map(|stat| key(stat.pob_name()));
    let hands = (HandStat::ALL.iter())
        .filter(|stat| stat.family() == family)
        .flat_map(|stat| {
            (Hand::ALL.iter())
                .map(|hand| key(hand.pob_name()).join(&CanonKey::Str(stat.pob_name().to_owned())))
        });
    let list = (family == SkillDpsEntry::FAMILY).then(|| key(SkillDpsEntry::POB_KEY));
    stats.chain(hands).chain(list).collect()
}

#[derive(Deserialize)]
struct WritersFile {
    schema: String,
    writers: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

fn pob_writers(
    workspace: &Workspace,
) -> Result<BTreeMap<(Actor, TypedPath), Vec<String>>, CliError> {
    let what = "writers.toml";
    let text = workspace.read_text(&format!("{META}/{what}"))?;
    let file: WritersFile = toml::from_str(&text).map_err(|err| CliError::corpus(what, err))?;
    if file.schema != "writers.v1" {
        return Err(CliError::corpus(what, "the schema is not writers.v1"));
    }
    let mut writers = BTreeMap::new();
    for (actor, keys) in file.writers {
        let Ok(actor @ (Actor::Player | Actor::Minion)) = actor.parse::<Actor>() else {
            continue;
        };
        for (path, list) in keys {
            let path = TypedPath::parse(&path).map_err(|err| CliError::corpus(what, err))?;
            writers.insert((actor, path), list);
        }
    }
    Ok(writers)
}

impl fmt::Display for Diff {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if !self.sliced {
            return writeln!(f, "no oracle slice scores {}", self.fixture);
        }
        writeln!(
            f,
            "fixture {}: {} records pass, {} do not",
            self.fixture,
            self.passing,
            self.failing.len()
        )?;
        for (key, status) in &self.failing {
            writeln!(f, "  {status} {} {}", key.actor, key.assertion.as_str())?;
        }
        for note in &self.notes {
            writeln!(f, "{note}")?;
        }
        let Some(a) = &self.attribution else {
            return Ok(());
        };
        match &a.first {
            Some(first) => {
                self.divergence(f, "first divergence at a reliable checkpoint", first)?
            }
            None => writeln!(f, "first divergence: none")?,
        }
        for candidate in &a.candidates {
            let label = format!(
                "candidate stages at a {} boundary",
                candidate.boundary.as_str()
            );
            self.divergence(f, &label, candidate)?;
        }
        for unmapped in &a.unmapped {
            self.unmapped(f, unmapped)?;
        }
        for (side, keys) in [("ours", &a.unmatched_ours), ("PoB", &a.unmatched_pob)] {
            for key in keys {
                writeln!(f, "unmatched {side} instance {}", instance(key))?;
            }
        }
        for unscored in &a.unscored {
            let (path, at) = (&unscored.path, instance(&unscored.ours));
            writeln!(f, "unscored {path} at {at}: {}", unscored.kind)?;
        }
        Ok(())
    }
}

impl Diff {
    fn divergence(&self, f: &mut fmt::Formatter<'_>, label: &str, d: &Divergence) -> fmt::Result {
        writeln!(
            f,
            "{label}: ours {}, PoB {}",
            instance(&d.ours),
            instance(&d.pob)
        )?;
        writeln!(
            f,
            "  stages: {}",
            list(d.stages.iter().map(Name::to_string))
        )?;
        for (path, verdict) in &d.paths {
            let pob = value(&self.pob, &d.pob, path);
            let ours = value(&self.ours, &d.ours, path);
            writeln!(
                f,
                "  {path} {}: PoB {pob}, ours {ours}",
                Status::from(*verdict)
            )?;
            let writers = self.writers.get(&(d.actor, path.clone()));
            writeln!(f, "    PoB writers: {}", writers_list(writers))?;
        }
        Ok(())
    }

    fn unmapped(&self, f: &mut fmt::Formatter<'_>, c: &Candidates) -> fmt::Result {
        let stages = list(c.stages.iter().map(Name::to_string));
        writeln!(
            f,
            "unmapped {} {}: candidate stages {stages}",
            c.actor, c.path
        )?;
        writeln!(f, "  PoB writers: {}", writers_list(Some(&c.pob_writers)))
    }
}

/// The value at `path` of the instance `key` among `instances`, in canon, or `absent`.
fn value(instances: &[Instance], key: &InstanceKey, path: &TypedPath) -> String {
    (instances.iter())
        .find(|instance| instance.key == *key)
        .and_then(|instance| instance.output.as_ref()?.get(path))
        .map_or_else(|| "absent".to_owned(), canon::encode)
}

/// An instance key with each field reduced to an excerpt: the skill id is untrusted.
fn instance(key: &InstanceKey) -> String {
    let fields: Vec<String> = key.to_string().split('|').map(excerpt).collect();
    fields.join("|")
}

fn list(items: impl Iterator<Item = String>) -> String {
    let items: Vec<String> = items.collect();
    if items.is_empty() {
        "none".to_owned()
    } else {
        items.join(", ")
    }
}

/// PoB's writers, each reduced to an excerpt: they are untrusted text.
fn writers_list(writers: Option<&Vec<String>>) -> String {
    list(writers.into_iter().flatten().map(|writer| excerpt(writer)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(family: OutFamily) -> Vec<String> {
        family_paths(family)
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn family_paths_lists_a_family_s_stats_hand_stats_or_skill_dps_list() {
        assert!(paths(OutFamily::Pools).contains(&"/Life".to_owned()));
        assert!(!paths(OutFamily::Pools).contains(&"/Str".to_owned()));
        let hands = paths(OutFamily::HandOffence);
        assert!(hands.iter().any(|p| p.starts_with("/MainHand/")));
        assert!(hands.iter().any(|p| p.starts_with("/OffHand/")));
        assert_eq!(paths(OutFamily::SkillDps), ["/SkillDPS"]);
    }
}

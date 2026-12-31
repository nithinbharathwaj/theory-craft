//! The projection of an actor's results to PoB's output table: the writers of flags, hand tables
//! and the `SkillDPS` list, a snapshot of every shape, and the round trip of every committed L4
//! golden's player output through the typed stores.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tc_core::budget::{BudgetLimits, Counter, RequestBudget};
use tc_core::canon::{self, CanonValue};
use tc_engine::{
    ActorRef, CalcError, Envs, Hand, HandStat, InvocationId, Label, OutFamily, OutStat, PassEnv,
    PassKind, Schedule, Scope, SkillDpsEntry, Stage, StageCtx, StageId, StatStore, State,
    ValueKind,
};
use tc_moddb::Precision;

type Body<'a> = dyn Fn(&mut StageCtx<'_>) -> Result<(), CalcError> + Send + Sync + 'a;

/// A stage that runs `body` and declares `writes`.
struct Writer<'a> {
    writes: &'static [OutFamily],
    body: &'a Body<'a>,
}

impl Stage for Writer<'_> {
    fn id(&self) -> StageId {
        StageId::new("writer")
    }

    fn writes(&self) -> &'static [OutFamily] {
        self.writes
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        (self.body)(ctx)
    }
}

/// Runs `body` once, as a stage declaring `writes`, on envs whose main state has the player.
fn run_with(
    writes: &'static [OutFamily],
    budget: &mut RequestBudget,
    body: &Body<'_>,
) -> Result<Envs, CalcError> {
    let stage = Writer { writes, body };
    let mut schedule = Schedule::new();
    schedule.begin_pass(PassKind::Main, PassEnv::Main, budget)?;
    schedule.invoke(&stage, Scope::actor(ActorRef::Player), budget)?;
    schedule.end_pass(budget)?;
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(ActorRef::Player, budget)?;
    let mut envs = Envs::new(state);
    schedule.run(&mut envs, budget)?;
    Ok(envs)
}

fn player(envs: &Envs) -> &StatStore {
    envs.get(PassEnv::Main).stats(ActorRef::Player).unwrap()
}

fn flat(store: &StatStore) -> String {
    let projected = store.project(&mut RequestBudget::default()).unwrap();
    canon::encode_flat(&projected).unwrap()
}

fn entry(name: &str, dps: f64, source: Option<&str>) -> SkillDpsEntry {
    SkillDpsEntry {
        name: name.to_owned(),
        dps,
        count: 1.0,
        trigger: None,
        skill_part: None,
        source: source.map(str::to_owned),
    }
}

#[test]
fn projection_snapshot_shows_every_shape_of_the_output() {
    let mut budget = RequestBudget::default();
    let envs = run_with(&OutFamily::ALL, &mut budget, &|ctx| {
        let player = ActorRef::Player;
        ctx.set_stat(player, OutStat::Life, 1234.0)?;
        ctx.set_stat(player, OutStat::Mana, 0.0)?;
        ctx.set_stat(player, OutStat::GearArmour, -0.0)?;
        ctx.set_flag(player, OutStat::LifeHasOverride, false)?;
        ctx.set_flag(player, OutStat::CappingES, true)?;
        ctx.set_hand_stat(player, Hand::MainHand, HandStat::Speed, 1.2)?;
        ctx.set_hand_stat(player, Hand::MainHand, HandStat::Accuracy, 0.0)?;
        ctx.add_hand(player, Hand::OffHand)?;
        ctx.push_skill_dps(player, entry("Fireball", 4.5, None))?;
        ctx.push_skill_dps(player, entry("Best Ignite DPS", 0.0, Some("Fireball")))?;
        ctx.add_skill_dps(player)
    })
    .unwrap();
    let lines = flat(player(&envs)).replace(",\"/", ",\n\"/");
    insta::assert_snapshot!("projection_every_shape", lines);
}

#[test]
fn an_empty_store_projects_the_empty_table_and_empty_collections_stay() {
    let mut budget = RequestBudget::default();
    let envs = run_with(&[], &mut budget, &|_| Ok(())).unwrap();
    let projected = player(&envs).project(&mut budget).unwrap();
    assert_eq!(projected, CanonValue::Empty);
    let writes = &[OutFamily::SkillDps, OutFamily::HandOffence];
    let envs = run_with(writes, &mut budget, &|ctx| {
        ctx.add_skill_dps(ActorRef::Player)?;
        ctx.add_hand(ActorRef::Player, Hand::OffHand)?;
        ctx.add_hand(ActorRef::Player, Hand::OffHand)
    })
    .unwrap();
    assert_eq!(
        flat(player(&envs)),
        r#"{"/OffHand":{"$t":"empty"},"/SkillDPS":{"$t":"empty"}}"#
    );
}

#[test]
fn writers_reject_undeclared_families_and_values_of_the_wrong_lua_type() {
    let mut budget = RequestBudget::default();
    let player = ActorRef::Player;
    let cases: [(&Body<'_>, &str); 6] = [
        (&|ctx| ctx.set_flag(player, OutStat::Life, true), "Life"),
        (
            &|ctx| ctx.set_label(player, OutStat::Life, Label::Text("0".into())),
            "Life",
        ),
        (
            &|ctx| ctx.set_flag(player, OutStat::CappingES, true),
            "undeclared",
        ),
        (
            &|ctx| ctx.set_hand_stat(player, Hand::OffHand, HandStat::Speed, 1.0),
            "undeclared",
        ),
        (
            &|ctx| ctx.push_skill_dps(player, entry("Spark", 1.0, None)),
            "undeclared",
        ),
        (&|ctx| ctx.add_hand(player, Hand::OffHand), "undeclared"),
    ];
    for (body, want) in cases {
        let err = run_with(&[OutFamily::Pools], &mut budget, body).unwrap_err();
        match (err, want) {
            (CalcError::UndeclaredWrite { .. }, "undeclared") => {}
            (
                CalcError::WrongKind {
                    stat,
                    expected: ValueKind::Number,
                    ..
                },
                want,
            ) if stat == want => {}
            (err, want) => panic!("{want}: {err:?}"),
        }
    }
    let err = run_with(&[OutFamily::Pools], &mut budget, &|ctx| {
        ctx.add_skill_dps(player)
    });
    assert!(
        matches!(err, Err(CalcError::UndeclaredWrite { family, .. }) if family == OutFamily::SkillDps)
    );
}

#[test]
fn replay_reads_a_label_leaf_as_the_number_or_string_pob_wrote() {
    assert_eq!(label(&CanonValue::Number(0.0)), Label::Number(0.0));
    assert_eq!(label(&CanonValue::Str("0".into())), Label::Text("0".into()));
}

#[test]
fn push_skill_dps_reserves_the_entry_heap_and_project_charges_its_table() {
    let used = |name: &str| {
        let mut budget = RequestBudget::default();
        let name = name.to_owned();
        let push = move |ctx: &mut StageCtx<'_>| {
            ctx.push_skill_dps(ActorRef::Player, entry(&name, 1.0, None))
        };
        run_with(&[OutFamily::SkillDps], &mut budget, &push).unwrap();
        budget.used(Counter::Memory)
    };
    assert_eq!(used("Spark of a longer name") - used("Spark"), 17);

    let mut budget = RequestBudget::default();
    let envs = run_with(&[OutFamily::SkillDps], &mut budget, &|ctx| {
        ctx.push_skill_dps(ActorRef::Player, entry("Spark", 1.0, None))
    })
    .unwrap();
    let limits = BudgetLimits::default().with(Counter::Memory, 0);
    let err = player(&envs).project(&mut RequestBudget::new(limits));
    assert!(
        matches!(err, Err(CalcError::BudgetExceeded(exceeded)) if exceeded.counter == Counter::Memory)
    );
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The ids of the L4 fixtures with a committed golden.
fn golden_fixtures() -> Vec<String> {
    let dir = root().join("tests/crosscheck/golden/L4");
    let mut ids: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.join("golden.json").is_file())
        .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        .collect();
    ids.sort();
    ids
}

/// The player output of fixture `id`'s committed `golden.json`, by typed path.
fn golden_player(id: &str) -> BTreeMap<String, CanonValue> {
    let path = root().join(format!("tests/crosscheck/golden/L4/{id}/golden.json"));
    let golden: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let output = serde_json::to_vec(&golden["actors"]["player"]["output"]).unwrap();
    let table = canon::decode_flat(&output).unwrap();
    let flat = canon::flatten(&table).unwrap();
    let flat = flat.into_iter();
    flat.map(|(path, leaf)| (path.as_str().to_owned(), leaf.clone()))
        .collect()
}

/// Where a projected path lives in the typed stores.
enum Target<'p> {
    Stat(OutStat),
    HandTable(Hand),
    HandStat(Hand, HandStat),
    SkillDpsList,
    SkillDpsField(usize, &'p str),
    Undeclared,
}

/// The typed target of `path`, or `None` for a path outside the declared outputs.
fn target(path: &str) -> Option<Target<'_>> {
    let mut parts = path.strip_prefix('/')?.split('/');
    let (first, second, third) = (parts.next()?, parts.next(), parts.next());
    if let Some(stat) = OutStat::from_pob(first) {
        return Some(Target::Stat(stat));
    }
    if let Some(hand) = Hand::ALL.into_iter().find(|hand| hand.pob_name() == first) {
        let Some(stat) = second else {
            return Some(Target::HandTable(hand));
        };
        let Some(stat) = HandStat::from_pob(stat) else {
            return Some(Target::Undeclared);
        };
        return Some(Target::HandStat(hand, stat));
    }
    if first != SkillDpsEntry::POB_KEY {
        return None;
    }
    let Some(index) = second else {
        return Some(Target::SkillDpsList);
    };
    let index = index.strip_prefix('#').and_then(|n| n.parse().ok());
    let field = third.filter(|field| SkillDpsEntry::FIELDS.contains(field));
    let Some((index, field)) = index.zip(field) else {
        return Some(Target::Undeclared);
    };
    Some(Target::SkillDpsField(index, field))
}

fn number(leaf: &CanonValue) -> f64 {
    let CanonValue::Number(value) = leaf else {
        panic!("{leaf:?} is not a number")
    };
    *value
}

fn label(leaf: &CanonValue) -> Label {
    match leaf {
        CanonValue::Number(value) => Label::Number(*value),
        CanonValue::Str(text) => Label::Text(text.clone()),
        other => panic!("{other:?} is not a label"),
    }
}

fn text(leaf: Option<&&CanonValue>) -> Option<String> {
    leaf.map(|leaf| match leaf {
        CanonValue::Str(text) => text.clone(),
        other => panic!("{other:?} is not a string"),
    })
}

/// A `SkillDPS` entry from its fields, by PoB key.
fn skill_dps_entry(fields: &BTreeMap<&str, &CanonValue>) -> SkillDpsEntry {
    SkillDpsEntry {
        name: text(fields.get("name")).unwrap(),
        dps: number(fields["dps"]),
        count: number(fields["count"]),
        trigger: text(fields.get("trigger")),
        skill_part: text(fields.get("skillPart")),
        source: text(fields.get("source")),
    }
}

/// Writes every declared path of `output` through the stage's writers.
fn replay(ctx: &mut StageCtx<'_>, output: &BTreeMap<String, CanonValue>) -> Result<(), CalcError> {
    let player = ActorRef::Player;
    let mut entries: BTreeMap<usize, BTreeMap<&str, &CanonValue>> = BTreeMap::new();
    for (path, leaf) in output {
        match target(path) {
            None | Some(Target::Undeclared) => {}
            Some(Target::Stat(stat)) => match (stat.kind(), leaf) {
                (ValueKind::Bool, CanonValue::Bool(value)) => ctx.set_flag(player, stat, *value)?,
                (ValueKind::Number, leaf) => ctx.set_stat(player, stat, number(leaf))?,
                (ValueKind::Label, leaf) => ctx.set_label(player, stat, label(leaf))?,
                (kind, leaf) => panic!("{path}: {leaf:?} is not a {kind:?}"),
            },
            Some(Target::HandTable(hand)) => ctx.add_hand(player, hand)?,
            Some(Target::HandStat(hand, stat)) => {
                ctx.set_hand_stat(player, hand, stat, number(leaf))?;
            }
            Some(Target::SkillDpsList) => ctx.add_skill_dps(player)?,
            Some(Target::SkillDpsField(index, field)) => {
                entries.entry(index).or_default().insert(field, leaf);
            }
        }
    }
    let indices: Vec<usize> = entries.keys().copied().collect();
    assert_eq!(indices, (1..=indices.len()).collect::<Vec<_>>());
    for fields in entries.values() {
        ctx.push_skill_dps(player, skill_dps_entry(fields))?;
    }
    Ok(())
}

#[test]
fn projection_round_trips_every_golden_player_output_through_the_typed_stores() {
    let (mut multi_entry, mut missing_field) = (false, false);
    let (mut main_hand, mut off_hand) = (false, false);
    let mut undeclared = Vec::new();
    for id in golden_fixtures() {
        let golden = golden_player(&id);
        undeclared.extend(
            (golden.keys())
                .filter(|path| matches!(target(path), Some(Target::Undeclared)))
                .map(|path| format!("{id} {path}")),
        );
        let mut budget = RequestBudget::default();
        let envs = run_with(&OutFamily::ALL, &mut budget, &|ctx| replay(ctx, &golden)).unwrap();
        let projected = player(&envs).project(&mut budget).unwrap();
        let projected = canon::flatten(&projected).unwrap();
        let projected: BTreeMap<&str, String> = projected
            .iter()
            .map(|(path, leaf)| (path.as_str(), canon::encode(leaf)))
            .collect();
        let declared: BTreeMap<&str, String> = golden
            .iter()
            .filter(|(path, _)| !matches!(target(path), None | Some(Target::Undeclared)))
            .map(|(path, leaf)| (path.as_str(), canon::encode(leaf)))
            .collect();
        assert_eq!(projected, declared, "{id}");
        assert!(
            declared.len() > 50,
            "{id}: {} declared paths",
            declared.len()
        );
        multi_entry |= declared.contains_key("/SkillDPS/#2/name");
        missing_field |= declared.contains_key("/SkillDPS/#3/source")
            && !declared.contains_key("/SkillDPS/#1/source");
        main_hand |= declared.keys().any(|path| path.starts_with("/MainHand/"));
        off_hand |= declared.keys().any(|path| path.starts_with("/OffHand/"));
    }
    assert!(multi_entry, "no golden has a multi-entry SkillDPS");
    assert!(
        missing_field,
        "no golden has a missing and a present SkillDPS field"
    );
    assert!(main_hand, "no golden has a stat in the MainHand table");
    assert!(off_hand, "no golden has a stat in the OffHand table");
    let known = tc_crosscheck::pin_divergences::PinDivergences::committed().unwrap();
    if let Err(drift) = known
        .check("projection.declared")
        .unwrap()
        .verify(undeclared)
    {
        panic!("{drift}");
    }
}

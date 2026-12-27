//! The keystone merges on hand-built ModDbs.

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use tc_core::canon::{self, CanonKey, CanonValue};
use tc_core::model::{Modifier, VarId};
use tc_core::{ModSource, ParseResult, RequestBudget};
use tc_engine::perform::{KeystoneMerge, Keystones};
use tc_engine::{CalcError, InvocationId, OutFamily, Stage, StageCtx, StageId, State};

use common::DATA;
use common::stage::{PLAYER, run, unsupported};

/// A `Keystone` LIST mod naming `value` (canon JSON), from `source`, with `tags` as `"#1":{…},`
/// entries.
fn keystone(value: &str, source: &str, tags: &str) -> Modifier {
    let json = format!(
        r#"{{{tags}"flags":0,"keywordFlags":0,"name":"Keystone","source":"{source}","type":"LIST","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

fn start() -> Keystones<'static> {
    Keystones::new(&DATA, DATA.oracle(), KeystoneMerge::Start)
}

fn after_buffs() -> Keystones<'static> {
    Keystones::new(&DATA, DATA.oracle(), KeystoneMerge::AfterBuffs)
}

/// The player's mods named `name`, in canon.
fn player_mods(state: &State, name: &str) -> Option<String> {
    let snapshot = state.mods_snapshot(PLAYER).unwrap();
    let CanonValue::Object(actor) = snapshot else {
        panic!("{snapshot:?}");
    };
    let CanonValue::Array(layers) = &actor[&CanonKey::Str("layers".into())] else {
        panic!("{actor:?}");
    };
    let CanonValue::Object(layer) = &layers[0] else {
        panic!("{layers:?}");
    };
    let CanonValue::Object(mods) = &layer[&CanonKey::Str("mods".into())] else {
        return None;
    };
    mods.get(&CanonKey::Str(name.into())).map(canon::encode)
}

fn keystones(state: &State) -> Vec<&str> {
    state.keystones().iter().map(AsRef::as_ref).collect()
}

/// A stage that sets the player's condition `Focused`.
#[derive(Debug)]
struct Focus;

impl Stage for Focus {
    fn id(&self) -> StageId {
        StageId::new("test.focus")
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        ctx.set_condition(PLAYER, VarId::from_pob("Focused"), true)
    }
}

#[test]
fn merge_adds_a_tree_keystones_mods_with_their_own_source() {
    let state = run(
        &[&start()],
        vec![keystone(r#""Chaos Inoculation""#, "Tree56349", "")],
    );
    assert_eq!(keystones(&state), ["Chaos Inoculation"]);
    let life = r#"[{"flags":0,"keywordFlags":0,"name":"Life","source":"Tree:56349","type":"OVERRIDE","value":1}]"#;
    assert_eq!(player_mods(&state, "Life").as_deref(), Some(life));
    let flag = r#"[{"flags":0,"keywordFlags":0,"name":"ChaosInoculation","source":"Tree:56349","type":"FLAG","value":true}]"#;
    assert_eq!(
        player_mods(&state, "ChaosInoculation").as_deref(),
        Some(flag)
    );
    assert_eq!(unsupported(&state), [] as [&str; 0]);
}

#[test]
fn merge_adds_a_keystone_named_twice_once() {
    let mods = vec![
        keystone(r#""Chaos Inoculation""#, "Tree56349", ""),
        keystone(r#""Chaos Inoculation""#, "Custom:A", ""),
    ];
    let state = run(&[&start(), &after_buffs()], mods);
    assert_eq!(keystones(&state), ["Chaos Inoculation"]);
    let flag = r#"[{"flags":0,"keywordFlags":0,"name":"ChaosInoculation","source":"Tree:56349","type":"FLAG","value":true}]"#;
    assert_eq!(
        player_mods(&state, "ChaosInoculation").as_deref(),
        Some(flag)
    );
}

#[test]
fn merge_finds_a_keystone_by_its_lowercase_name_and_keys_it_by_the_name_listed() {
    let mods = vec![
        keystone(r#""chaos inoculation""#, "Tree56349", ""),
        keystone(r#""Chaos Inoculation""#, "Tree56349", ""),
    ];
    let state = run(&[&start()], mods);
    assert_eq!(
        keystones(&state),
        ["chaos inoculation", "Chaos Inoculation"]
    );
    let flag = r#"{"flags":0,"keywordFlags":0,"name":"ChaosInoculation","source":"Tree:56349","type":"FLAG","value":true}"#;
    let twice = format!("[{flag},{flag}]");
    assert_eq!(player_mods(&state, "ChaosInoculation"), Some(twice));
}

#[test]
fn merge_gives_a_keystone_from_elsewhere_its_listing_mods_source() {
    let state = run(
        &[&start()],
        vec![keystone(r#""Chaos Inoculation""#, "Custom:A", "")],
    );
    let flag = r#"[{"flags":0,"keywordFlags":0,"name":"ChaosInoculation","source":"Custom:A","type":"FLAG","value":true}]"#;
    assert_eq!(
        player_mods(&state, "ChaosInoculation").as_deref(),
        Some(flag)
    );
}

#[test]
fn merge_reports_a_name_no_keystone_has_and_skips_a_value_that_is_not_a_name() {
    let mods = vec![
        keystone(r#""Not A Keystone""#, "Tree1", ""),
        keystone("5", "Tree1", ""),
    ];
    let state = run(&[&start()], mods);
    assert_eq!(keystones(&state), [] as [&str; 0]);
    assert_eq!(unsupported(&state), ["perform.keystones_legacy"]);
    assert!(player_mods(&state, "Keystone").is_some());
    assert_eq!(player_mods(&state, "Life"), None);
}

#[test]
fn merge_after_buffs_adds_a_keystone_whose_condition_holds_only_then() {
    let focused = r##""#1":{"type":"Condition","var":"Focused"},"##;
    let mods = vec![
        keystone(r#""Chaos Inoculation""#, "Tree56349", ""),
        keystone(r#""Eldritch Battery""#, "Custom:A", focused),
    ];
    let first = run(&[&start()], mods.clone());
    assert_eq!(keystones(&first), ["Chaos Inoculation"]);
    assert_eq!(player_mods(&first, "EnergyShieldConvertToMana"), None);

    let state = run(&[&start(), &Focus, &after_buffs()], mods);
    assert_eq!(keystones(&state), ["Chaos Inoculation", "Eldritch Battery"]);
    let converted = r#"[{"flags":0,"keywordFlags":0,"name":"EnergyShieldConvertToMana","source":"Custom:A","type":"BASE","value":100}]"#;
    assert_eq!(
        player_mods(&state, "EnergyShieldConvertToMana").as_deref(),
        Some(converted)
    );
    let flag = r#"[{"flags":0,"keywordFlags":0,"name":"ChaosInoculation","source":"Tree:56349","type":"FLAG","value":true}]"#;
    assert_eq!(
        player_mods(&state, "ChaosInoculation").as_deref(),
        Some(flag)
    );
}

#[test]
fn merge_after_buffs_reports_a_keystone_read_of_an_unmodelled_step() {
    let charges = r##""#1":{"stat":"EnduranceCharges","thresholdStat":"EnduranceChargesMax","type":"StatThreshold"},"##;
    let mods = vec![keystone(r#""Vaal Pact""#, "Custom:A", charges)];
    let first = run(&[&start()], mods.clone());
    assert_eq!(unsupported(&first), [] as [&str; 0]);
    let state = run(&[&start(), &after_buffs()], mods);
    assert_eq!(unsupported(&state), ["perform.charges_misc_buffs"]);
}

#[test]
fn merge_after_buffs_reports_a_keystone_read_of_a_charge_multiplier() {
    let charges = r##""#1":{"threshold":1,"type":"MultiplierThreshold","var":"PowerCharge"},"##;
    let mods = vec![keystone(r#""Vaal Pact""#, "Custom:A", charges)];
    let state = run(&[&start(), &after_buffs()], mods);
    assert_eq!(unsupported(&state), ["perform.charges_misc_buffs"]);
}

#[test]
fn merge_skips_an_empty_name_and_a_number_without_a_diagnostic() {
    let mods = vec![keystone(r#""""#, "Tree1", ""), keystone("5", "Tree1", "")];
    let state = run(&[&start()], mods);
    assert_eq!(keystones(&state), [] as [&str; 0]);
    assert_eq!(unsupported(&state), [] as [&str; 0]);
}

/// A mod source that answers every line with a `CanExplode` flag.
struct Exploding;

impl ModSource for Exploding {
    fn parse(&self, _: &str, _: &mut RequestBudget) -> Result<Option<ParseResult>, tc_core::Error> {
        let json = r#"{"flags":0,"keywordFlags":0,"name":"CanExplode","type":"FLAG","value":true}"#;
        let modifier = Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap();
        Ok(Some(ParseResult {
            mods: Some(vec![modifier]),
            extra: None,
        }))
    }
}

static EXPLODING: Exploding = Exploding;

#[test]
fn merge_reports_an_unmodelled_effect_of_a_merged_keystone_once() {
    let first = Keystones::new(&DATA, &EXPLODING, KeystoneMerge::Start);
    let second = Keystones::new(&DATA, &EXPLODING, KeystoneMerge::AfterBuffs);
    let focused = r##""#1":{"type":"Condition","var":"Focused"},"##;
    let mods = vec![
        keystone(r#""Chaos Inoculation""#, "Tree56349", ""),
        keystone(r#""Eldritch Battery""#, "Custom:A", focused),
    ];
    let state = run(&[&first, &Focus, &second], mods);
    assert_eq!(keystones(&state), ["Chaos Inoculation", "Eldritch Battery"]);
    assert_eq!(unsupported(&state), ["tree.explode"]);
    assert!(player_mods(&state, "CanExplode").is_some());
}

//! The offence family's schedule entries: the stage order, the per-pass scopes and the
//! `AfterOffence` checkpoint, and the hand-pass entry state against the dual-wield trace
//! (docs/design/notes/0010-offence-framework.md §3, §6).

// Tests may unwrap and panic (docs/standards/rust.md); clippy does not see helpers as tests.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::fs;
use std::path::Path;

use tc_core::budget::RequestBudget;
use tc_engine::offence::{AttackHands, OffencePass, OffenceStages, PassList};
use tc_engine::{
    ActorRef, CalcError, Hand, InvocationId, OutFamily, PassEnv, PassKind, Schedule, Scope,
    SkillFlags, SkillId, Stage, StageCtx, StageId, State, Step,
};
use tc_moddb::Precision;

/// A stage that does nothing, under the id of a slot.
struct Stub(&'static str);

impl Stage for Stub {
    fn id(&self) -> StageId {
        StageId::new(self.0)
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, _: &mut StageCtx<'_>, _: &InvocationId) -> Result<(), CalcError> {
        Ok(())
    }
}

const STUBS: [Stub; 25] = [
    Stub("offence.skill_data"),
    Stub("offence.costs"),
    Stub("offence.conversion"),
    Stub("offence.pass_list"),
    Stub("offence.hit_chance_speed"),
    Stub("offence.combine_speed"),
    Stub("offence.hand_buffs"),
    Stub("offence.crit"),
    Stub("offence.damage_effects"),
    Stub("offence.hit_damage"),
    Stub("offence.leech"),
    Stub("offence.average_dps"),
    Stub("offence.combine_dps"),
    Stub("offence.combine_leech"),
    Stub("offence.ailment_threshold"),
    Stub("offence.secondary_chances"),
    Stub("offence.ailment_chances"),
    Stub("offence.nondamaging_chances"),
    Stub("offence.damaging_ailments"),
    Stub("offence.nondamaging_ailments"),
    Stub("offence.combine_ailments"),
    Stub("offence.combine_nondamaging"),
    Stub("offence.skill_dot"),
    Stub("offence.per_second_costs"),
    Stub("offence.combined_dps"),
];

fn stages(stubs: &[Stub; 25]) -> OffenceStages<'_> {
    OffenceStages {
        skill_data: &stubs[0],
        costs: &stubs[1],
        conversion: &stubs[2],
        pass_list: &stubs[3],
        hit_chance_speed: &stubs[4],
        combine_speed: &stubs[5],
        hand_buffs: &stubs[6],
        crit: &stubs[7],
        damage_effects: &stubs[8],
        hit_damage: &stubs[9],
        leech: &stubs[10],
        average_dps: &stubs[11],
        combine_dps: &stubs[12],
        combine_leech: &stubs[13],
        ailment_threshold: &stubs[14],
        secondary_chances: &stubs[15],
        ailment_chances: &stubs[16],
        nondamaging_chances: &stubs[17],
        damaging_ailments: &stubs[18],
        nondamaging_ailments: &stubs[19],
        combine_ailments: &stubs[20],
        combine_nondamaging: &stubs[21],
        skill_dot: &stubs[22],
        per_second_costs: &stubs[23],
        combined_dps: &stubs[24],
    }
}

/// The instance keys of the steps offence pushes for the player's `skill` in a main pass, after
/// running them on a state with the player and the skill.
fn keys(skill: &str, passes: PassList) -> Vec<String> {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    state.add_actor(ActorRef::Player, &mut budget).unwrap();
    let id = SkillId::new(skill).unwrap();
    let main = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
    let scope = Scope::in_perform(ActorRef::Player, main);

    let mut schedule = Schedule::new();
    schedule
        .begin_pass(PassKind::Main, PassEnv::Main, &mut budget)
        .unwrap();
    stages(&STUBS)
        .push(&mut schedule, &scope, passes, &mut budget)
        .unwrap();
    schedule.end_pass(&mut budget).unwrap();
    let keys = schedule
        .steps()
        .iter()
        .filter_map(|step| match step {
            Step::Run { id, .. } => Some(id.to_string()),
            Step::Checkpoint { instance } => Some(instance.to_string()),
            _ => None,
        })
        .collect();
    schedule
        .run(&mut tc_engine::Envs::new(state), &mut budget)
        .unwrap();
    keys
}

#[test]
fn dual_wield_runs_each_loop_hand_by_hand_between_skill_level_stages() {
    let keys = keys("BoneshatterPlayer", PassList::Attack(AttackHands::Both));
    let want = [
        "offence.skill_data|player|BoneshatterPlayer|-|main|1",
        "offence.costs|player|BoneshatterPlayer|-|main|1",
        "offence.conversion|player|BoneshatterPlayer|-|main|1",
        "offence.pass_list|player|BoneshatterPlayer|-|main|1",
        "offence.hit_chance_speed|player|BoneshatterPlayer|MainHand|main|1",
        "offence.hit_chance_speed|player|BoneshatterPlayer|OffHand|main|1",
        "offence.combine_speed|player|BoneshatterPlayer|-|main|1",
        "offence.hand_buffs|player|BoneshatterPlayer|MainHand|main|1",
        "offence.crit|player|BoneshatterPlayer|MainHand|main|1",
        "offence.damage_effects|player|BoneshatterPlayer|MainHand|main|1",
        "offence.hit_damage|player|BoneshatterPlayer|MainHand|main|1",
        "offence.leech|player|BoneshatterPlayer|MainHand|main|1",
        "offence.average_dps|player|BoneshatterPlayer|MainHand|main|1",
        "offence.hand_buffs|player|BoneshatterPlayer|OffHand|main|1",
        "offence.crit|player|BoneshatterPlayer|OffHand|main|1",
        "offence.damage_effects|player|BoneshatterPlayer|OffHand|main|1",
        "offence.hit_damage|player|BoneshatterPlayer|OffHand|main|1",
        "offence.leech|player|BoneshatterPlayer|OffHand|main|1",
        "offence.average_dps|player|BoneshatterPlayer|OffHand|main|1",
        "offence.combine_dps|player|BoneshatterPlayer|-|main|1",
        "offence.combine_leech|player|BoneshatterPlayer|-|main|1",
        "offence.ailment_threshold|player|BoneshatterPlayer|-|main|1",
        "offence.secondary_chances|player|BoneshatterPlayer|MainHand|main|1",
        "offence.ailment_chances|player|BoneshatterPlayer|MainHand|main|1",
        "offence.nondamaging_chances|player|BoneshatterPlayer|MainHand|main|1",
        "offence.damaging_ailments|player|BoneshatterPlayer|MainHand|main|1",
        "offence.nondamaging_ailments|player|BoneshatterPlayer|MainHand|main|1",
        "offence.secondary_chances|player|BoneshatterPlayer|OffHand|main|1",
        "offence.ailment_chances|player|BoneshatterPlayer|OffHand|main|1",
        "offence.nondamaging_chances|player|BoneshatterPlayer|OffHand|main|1",
        "offence.damaging_ailments|player|BoneshatterPlayer|OffHand|main|1",
        "offence.nondamaging_ailments|player|BoneshatterPlayer|OffHand|main|1",
        "offence.combine_ailments|player|BoneshatterPlayer|-|main|1",
        "offence.combine_nondamaging|player|BoneshatterPlayer|-|main|1",
        "offence.skill_dot|player|BoneshatterPlayer|-|main|1",
        "offence.per_second_costs|player|BoneshatterPlayer|-|main|1",
        "offence.combined_dps|player|BoneshatterPlayer|-|main|1",
        "AfterOffence|player|BoneshatterPlayer|-|main|1",
    ];
    assert_eq!(keys, want);
}

#[test]
fn a_spell_runs_each_loop_once_with_no_hand() {
    let keys = keys("FireballPlayer", PassList::NonAttack);
    let want = [
        "offence.skill_data|player|FireballPlayer|-|main|1",
        "offence.costs|player|FireballPlayer|-|main|1",
        "offence.conversion|player|FireballPlayer|-|main|1",
        "offence.pass_list|player|FireballPlayer|-|main|1",
        "offence.hit_chance_speed|player|FireballPlayer|-|main|1",
        "offence.combine_speed|player|FireballPlayer|-|main|1",
        "offence.hand_buffs|player|FireballPlayer|-|main|1",
        "offence.crit|player|FireballPlayer|-|main|1",
        "offence.damage_effects|player|FireballPlayer|-|main|1",
        "offence.hit_damage|player|FireballPlayer|-|main|1",
        "offence.leech|player|FireballPlayer|-|main|1",
        "offence.average_dps|player|FireballPlayer|-|main|1",
        "offence.combine_dps|player|FireballPlayer|-|main|1",
        "offence.combine_leech|player|FireballPlayer|-|main|1",
        "offence.ailment_threshold|player|FireballPlayer|-|main|1",
        "offence.secondary_chances|player|FireballPlayer|-|main|1",
        "offence.ailment_chances|player|FireballPlayer|-|main|1",
        "offence.nondamaging_chances|player|FireballPlayer|-|main|1",
        "offence.damaging_ailments|player|FireballPlayer|-|main|1",
        "offence.nondamaging_ailments|player|FireballPlayer|-|main|1",
        "offence.combine_ailments|player|FireballPlayer|-|main|1",
        "offence.combine_nondamaging|player|FireballPlayer|-|main|1",
        "offence.skill_dot|player|FireballPlayer|-|main|1",
        "offence.per_second_costs|player|FireballPlayer|-|main|1",
        "offence.combined_dps|player|FireballPlayer|-|main|1",
        "AfterOffence|player|FireballPlayer|-|main|1",
    ];
    assert_eq!(keys, want);
}

#[test]
fn an_attack_no_hand_can_use_skips_the_loops() {
    let keys = keys("MeleeBowPlayer", PassList::Attack(AttackHands::Neither));
    let stages: Vec<_> = keys
        .iter()
        .map(|key| key.split('|').next().unwrap())
        .collect();
    assert_eq!(
        stages,
        [
            "offence.skill_data",
            "offence.costs",
            "offence.conversion",
            "offence.pass_list",
            "offence.combine_speed",
            "offence.combine_dps",
            "offence.combine_leech",
            "offence.ailment_threshold",
            "offence.combine_ailments",
            "offence.combine_nondamaging",
            "offence.skill_dot",
            "offence.per_second_costs",
            "offence.combined_dps",
            "AfterOffence",
        ]
    );
}

/// The trace of the pass-validation fixture with a different mace in each hand.
fn dual_wield_trace() -> serde_json::Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crosscheck/golden/L4/pass-dual-wield-maces-warrior-l50/trace.json");
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// The hand tables in the player's output at `point` of the main pass.
fn hand_tables(trace: &serde_json::Value, point: &str) -> Vec<Hand> {
    let capture = trace["captures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|capture| {
            capture["point"] == point && capture["actor"] == "player" && capture["pass"] == "main"
        })
        .unwrap();
    let output = capture["output"].as_object().unwrap();
    Hand::ALL
        .into_iter()
        .filter(|hand| {
            let prefix = format!("/{}/", hand.pob_name());
            output.keys().any(|key| key.starts_with(&prefix))
        })
        .collect()
}

#[test]
fn dual_wield_hand_passes_start_from_the_tables_the_pass_list_creates() {
    let trace = dual_wield_trace();
    let list = PassList::Attack(AttackHands::Both);
    assert_eq!(
        hand_tables(&trace, "offence.entry"),
        [],
        "no hand table before offence"
    );
    assert_eq!(hand_tables(&trace, "offence.exit"), list.tables());
    // Each offence call creates both tables, empty, where the pass list is built.
    let writers: Vec<_> = trace["writes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|write| write["actor"] == "player" && write["class"] == "table")
        .filter_map(|write| {
            let hand = Hand::ALL
                .into_iter()
                .find(|hand| write["path"] == format!("/{}", hand.pob_name()))?;
            Some((hand, write["writer"].as_str().unwrap().to_owned()))
        })
        .collect();
    for (hand, writer) in &writers {
        let line = match hand {
            Hand::MainHand => "Modules/CalcOffence.lua:2669",
            Hand::OffHand => "Modules/CalcOffence.lua:2670",
        };
        assert_eq!(writer, line, "{hand:?}");
    }
    assert_eq!(
        writers.len(),
        2 * 3,
        "both tables in the main, Full DPS and skill calls"
    );
    assert_eq!(
        list.passes().collect::<Vec<_>>(),
        Hand::ALL.map(OffencePass::Hand)
    );
}

#[test]
fn dual_wield_entry_flags_give_a_pass_to_each_hand_whose_weapon_state_is_captured() {
    let trace = dual_wield_trace();
    let entries: Vec<_> = trace["captures"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|capture| capture["point"] == "offence.entry" && capture["actor"] == "player")
        .collect();
    assert_eq!(entries.len(), 3, "the main, Full DPS and skill calls");
    for entry in entries {
        let skill = &entry["state"]["data"]["skill"];
        let flags: SkillFlags = skill["flags"]
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, set)| set.as_bool() == Some(true))
            .map(|(name, _)| name.as_str())
            .collect();
        let passes: Vec<_> = PassList::from(&flags).passes().collect();
        let weapons = skill["weapons"].as_object().unwrap();
        let captured: Vec<_> = Hand::ALL
            .into_iter()
            .filter(|hand| weapons.contains_key(hand.pob_name()))
            .map(OffencePass::Hand)
            .collect();
        assert_eq!(passes, captured, "{}", entry["pass"]);
        for (hand, weapon) in weapons {
            assert!(weapon["data"].is_object(), "{hand} has its weapon source");
            assert!(
                weapon["cfg"].get("skillStats").is_none(),
                "{hand}: the pass list points the cfg at its table"
            );
        }
    }
}

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::canon;
use tc_core::model::{Modifier, Source};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::test_data::DATA;
use crate::{PassKind, SkillCalc, SkillFlags, SkillId, SkillRef, State};

fn modifier(name: &str, kind: &str, value: &str) -> Modifier {
    let json = format!(
        r#"{{"flags":0,"keywordFlags":0,"name":"{name}","type":"{kind}","value":{value}}}"#
    );
    Modifier::try_from(&canon::decode(json.as_bytes()).unwrap()).unwrap()
}

/// A player using `id` at `level`, as setup leaves it.
struct Case {
    id: &'static str,
    level: Option<u32>,
    data: Vec<(&'static str, ModValue)>,
    types: Vec<f64>,
    skill_mods: Vec<Modifier>,
    player_mods: Vec<Modifier>,
    stats: Vec<(OutStat, f64)>,
}

impl Case {
    fn new(id: &'static str, level: Option<u32>) -> Self {
        Self {
            id,
            level,
            data: Vec::new(),
            types: Vec::new(),
            skill_mods: Vec::new(),
            player_mods: Vec::new(),
            stats: vec![
                (OutStat::ManaUnreserved, 70.0),
                (OutStat::EnergyShield, 30.0),
            ],
        }
    }

    /// The state after the stage, or its error.
    fn run(self) -> Result<(State, SkillRef), CalcError> {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        state.add_actor(ActorRef::Player, &mut budget).unwrap();
        let id = SkillId::new(self.id).unwrap();
        let skill = state.add_skill(ActorRef::Player, id, &mut budget).unwrap();
        let mut cfg = QueryCfg::table();
        cfg.skill.types = self
            .types
            .iter()
            .map(|&kind| SkillTypeId::from_pob(kind).unwrap())
            .collect();
        let data: BTreeMap<Box<str>, ModValue> =
            self.data.into_iter().map(|(k, v)| (k.into(), v)).collect();
        let data = SkillData::try_from(data).unwrap();
        let mut calc = SkillCalc::new(SkillFlags::default(), data, cfg, [None, None]);
        calc.level = self.level;
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        let list = state.skill(&skill).unwrap().mod_list();
        let mod_db = state.mod_db(ActorRef::Player).unwrap();
        let world = state.world_mut();
        for modifier in self.skill_mods {
            world.add_mod(list, modifier, &mut budget).unwrap();
        }
        for modifier in self.player_mods {
            world.add_mod(mod_db, modifier, &mut budget).unwrap();
        }
        for (stat, value) in self.stats {
            let set = state.set_stat(ActorRef::Player, stat, value, &mut budget);
            set.unwrap();
        }
        let stage = Costs::new(&DATA);
        let invocation = InvocationId {
            stage: stage.id(),
            actor: ActorRef::Player,
            skill: Some(skill.clone()),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut state, &mut budget, &stage, &invocation);
        stage.run(&mut ctx, &invocation)?;
        Ok((state, skill))
    }
}

fn stat(state: &State, stat: OutStat) -> Option<f64> {
    state.stats(ActorRef::Player).unwrap().get(stat)
}

fn has(state: &State, stat: OutStat) -> Option<bool> {
    state.stats(ActorRef::Player).unwrap().flag(stat)
}

fn mechanics(state: &State) -> Vec<&'static str> {
    state
        .diagnostics()
        .iter()
        .filter_map(|diagnostic| match diagnostic.kind {
            DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
            _ => None,
        })
        .collect()
}

#[test]
fn level_cost_scaled_by_support_multiplier_and_increases_writes_every_resource() {
    let mut case = Case::new("FireballPlayer", Some(2));
    case.skill_mods = vec![
        modifier("SupportManaMultiplier", "MORE", "50"),
        modifier("ManaCost", "INC", "10"),
    ];
    let (state, _) = case.run().unwrap();
    // floor(12 * 1.5) = 18, then floor(18 * 1.1) = 19; the raw cost is not rounded.
    assert_eq!(stat(&state, OutStat::ManaCost), Some(19.0));
    assert_eq!(stat(&state, OutStat::ManaCostRaw), Some(1.1 * (12.0 * 1.5)));
    assert_eq!(has(&state, OutStat::ManaHasCost), Some(true));
    assert_eq!(stat(&state, OutStat::LifeCost), Some(0.0));
    assert_eq!(has(&state, OutStat::ESPercentPerSecondHasCost), Some(false));
    assert_eq!(stat(&state, OutStat::ManaPercentCostRaw), None);
    assert_eq!(stat(&state, OutStat::ManaCostPayablePool), Some(70.0));
    assert_eq!(mechanics(&state), Vec::<&str>::new());
}

#[test]
fn a_cost_per_minute_is_written_per_second_and_a_pre_damage_function_is_unsupported() {
    let (state, _) = Case::new("FlameblastPlayer", Some(1)).run().unwrap();
    // floor(round(337 / 60, 2)): the final base cost is floored for every resource.
    assert_eq!(stat(&state, OutStat::ManaPerSecondCost), Some(5.0));
    assert_eq!(has(&state, OutStat::ManaPerSecondHasCost), Some(true));
    assert_eq!(stat(&state, OutStat::ManaPerSecondCostRaw), None);
    assert_eq!(mechanics(&state), ["skill.embedded_function"]);
}

#[test]
fn an_unknown_level_reads_only_a_cost_every_level_shares() {
    let (state, _) = Case::new("MeleeUnarmedPlayer", None).run().unwrap();
    assert_eq!(has(&state, OutStat::ManaHasCost), Some(false));
    let err = Case::new("FireballPlayer", None).run().unwrap_err();
    assert!(matches!(err, CalcError::NoSkillLevel), "{err}");
    let err = Case::new("FireballPlayer", Some(999)).run().unwrap_err();
    assert!(matches!(err, CalcError::NoSkillLevel), "{err}");
}

#[test]
fn a_cost_override_is_read_before_the_level() {
    let mut case = Case::new("FireballPlayer", None);
    case.skill_mods = vec![modifier("BaseManaCostOverride", "OVERRIDE", "7")];
    let (state, _) = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaCost), Some(7.0));
}

#[test]
fn a_skill_with_no_cost_writes_only_the_payable_pool_with_shield_protecting_mana() {
    let mut case = Case::new("FireballPlayer", Some(2));
    case.skill_mods = vec![modifier("HasNoCost", "FLAG", "true")];
    case.player_mods = vec![modifier("EnergyShieldProtectsMana", "FLAG", "true")];
    let (state, _) = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaCost), None);
    assert_eq!(has(&state, OutStat::ManaHasCost), None);
    assert_eq!(stat(&state, OutStat::ManaCostPayablePool), Some(100.0));
}

#[test]
fn a_skill_without_a_base_cost_ignores_added_costs() {
    let mut case = Case::new("MinionMeleeStep", Some(1));
    case.skill_mods = vec![modifier("ManaCost", "BASE", "5")];
    let (state, _) = case.run().unwrap();
    assert_eq!(stat(&state, OutStat::ManaCost), None);
    assert_eq!(has(&state, OutStat::ManaHasCost), None);
    assert_eq!(stat(&state, OutStat::ManaCostPayablePool), Some(70.0));
}

#[test]
fn spell_cost_es_instead_of_mana_moves_the_cost_of_a_spell_only() {
    let run = |types: Vec<f64>| {
        let mut case = Case::new("FireballPlayer", Some(2));
        case.types = types;
        case.skill_mods = vec![
            modifier("SpellCostESInsteadOfMana", "FLAG", "true"),
            modifier("ManaCost", "BASE", "3"),
        ];
        case.run().unwrap().0
    };
    let spell = run(vec![2.0]);
    assert_eq!(stat(&spell, OutStat::ESCost), Some(15.0));
    assert_eq!(has(&spell, OutStat::ManaHasCost), Some(false));
    assert_eq!(stat(&spell, OutStat::ManaCost), Some(0.0));
    assert_eq!(stat(&spell, OutStat::ManaCostRaw), Some(0.0));
    let other = run(Vec::new());
    assert_eq!(stat(&other, OutStat::ManaCost), Some(15.0));
    assert_eq!(has(&other, OutStat::ESHasCost), Some(false));
}

#[test]
fn reservation_becoming_cost_adds_the_reserved_mana() {
    let mut case = Case::new("FireballPlayer", Some(2));
    case.types = vec![13.0];
    case.data = vec![
        ("manaReservationFlat", ModValue::Number(5.0)),
        ("manaReservationPercent", ModValue::Number(10.0)),
    ];
    case.stats.push((OutStat::Mana, 95.0));
    let (state, _) = case.run().unwrap();
    // 12 + 5 + floor(9.5), and round(9.5) - floor(9.5) = 1.
    assert_eq!(stat(&state, OutStat::ManaCost), Some(27.0));
}

#[test]
fn sacrificial_zeal_adds_a_quarter_of_the_mana_cost_as_spell_physical_damage() {
    let mut case = Case::new("FireballPlayer", Some(2));
    case.skill_mods = vec![modifier("Condition:SacrificialZeal", "FLAG", "true")];
    let (state, skill) = case.run().unwrap();
    let list = state.skill(&skill).unwrap().mod_list();
    let added = state.world().list_mods(list).unwrap()[1..].to_vec();
    let zeal = |name: &str| {
        let mut modifier = modifier(name, "BASE", "3");
        modifier.flags = ModFlags::SPELL;
        modifier.source = Some(Source::new("Sacrificial Zeal"));
        modifier
    };
    assert_eq!(added, [zeal("PhysicalMin"), zeal("PhysicalMax")]);
}

#[test]
fn a_corpse_explosion_is_unsupported() {
    let mut case = Case::new("FireballPlayer", Some(2));
    case.data = vec![("explodeCorpse", ModValue::Bool(true))];
    let (state, _) = case.run().unwrap();
    assert_eq!(mechanics(&state), ["offence.corpse_explosion"]);
}

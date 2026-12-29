use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::calc::conversion::{ConversionMatrix, ConversionSums};
use tc_core::model::Modifier;
use tc_core::stats::Hand;
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::offence::{AttackHands, PassList};
use crate::stages::setup::new_mod::NewMod;
use crate::{PassKind, SkillCalc, SkillData, SkillFlags, SkillId, SkillRef, State, WeaponSource};

const PLAYER: ActorRef = ActorRef::Player;
const SPELL: [&str; 2] = ["spell", "hit"];
const ATTACK: [&str; 3] = ["attack", "hit", "weapon1Attack"];

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

fn base(name: &str, value: f64) -> Modifier {
    NewMod::new(name, ModKind::Base, value).build()
}

fn modifier(name: &str, kind: ModKind, value: f64) -> Modifier {
    NewMod::new(name, kind, value).build()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

fn bits(value: Option<f64>) -> Option<u64> {
    value.map(f64::to_bits)
}

fn new_state(flags: &[&str], data: &[(&str, ModValue)]) -> (State, RequestBudget, SkillRef) {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    for actor in [PLAYER, ActorRef::Enemy] {
        state.add_actor(actor, &mut budget).unwrap();
    }
    let skill = state
        .add_skill(PLAYER, SkillId::new("Probe").unwrap(), &mut budget)
        .unwrap();
    let entries: BTreeMap<Box<str>, ModValue> = data
        .iter()
        .map(|(key, value)| (Box::from(*key), value.clone()))
        .collect();
    let hand = flags.contains(&"attack").then(QueryCfg::table);
    let calc = SkillCalc::new(
        SkillFlags::from_iter(flags.iter().copied()),
        SkillData::try_from(entries).unwrap(),
        QueryCfg::table(),
        [hand, None],
    );
    state.set_skill_calc(&skill, calc, &mut budget).unwrap();
    (state, budget, skill)
}

impl Rig {
    /// A player skill with `flags` and `data`, and no conversion.
    fn new(flags: &[&str], data: &[(&str, ModValue)]) -> Self {
        let (state, budget, skill) = new_state(flags, data);
        let mut rig = Self {
            state,
            budget,
            skill,
        };
        rig.with_ctx(None, |ctx, _| {
            ctx.set_conversion(PLAYER, ConversionMatrix::default())
                .unwrap();
        });
        rig
    }

    /// The rig of an attack whose main hand holds `weapon`.
    fn attack(weapon: WeaponSource) -> Self {
        let mut rig = Self::new(&ATTACK, &[]);
        let skill = rig.skill.clone();
        rig.with_ctx(None, |ctx, _| {
            for hand in Hand::ALL {
                ctx.add_hand(PLAYER, hand).unwrap();
            }
            let passes = PassList::Attack(AttackHands::MainHand);
            let sources = [Some(weapon), None];
            ctx.set_passes(PLAYER, &skill, passes, sources).unwrap();
        });
        rig
    }

    fn spell(data: &[(&str, ModValue)]) -> Self {
        Self::new(&SPELL, data)
    }

    fn skill_mod(&mut self, modifier: Modifier) -> &mut Self {
        let store = self.state.skill(&self.skill).unwrap().mod_list();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn actor_mod(&mut self, actor: ActorRef, modifier: Modifier) -> &mut Self {
        let store = self.state.mod_db(actor).unwrap();
        let world = self.state.world_mut();
        world.add_mod(store, modifier, &mut self.budget).unwrap();
        self
    }

    fn conversion(&mut self, sums: &ConversionSums) -> &mut Self {
        let matrix = ConversionMatrix::new(sums);
        self.with_ctx(None, |ctx, _| ctx.set_conversion(PLAYER, matrix).unwrap());
        self
    }

    fn with_ctx<T>(
        &mut self,
        hand: Option<Hand>,
        run: impl FnOnce(&mut StageCtx<'_>, &InvocationId) -> T,
    ) -> T {
        let stage = HitDamage::new();
        let invocation = invocation(&stage, &self.skill, hand);
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        run(&mut ctx, &invocation)
    }

    fn run(&mut self, hand: Option<Hand>) -> Result<(), CalcError> {
        let stage = HitDamage::new();
        let invocation = invocation(&stage, &self.skill, hand);
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    fn stat(&self, stat: HandStat) -> Option<f64> {
        let out = OutStat::from_pob(stat.pob_name()).unwrap();
        self.state.stats(PLAYER).unwrap().get(out)
    }

    fn hand(&self, stat: HandStat) -> Option<f64> {
        let stats = self.state.stats(PLAYER).unwrap();
        stats.hand(Hand::MainHand, stat)
    }
}

fn invocation(stage: &HitDamage, skill: &SkillRef, hand: Option<Hand>) -> InvocationId {
    InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: Some(skill.clone()),
        hand,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    }
}

#[test]
fn a_spell_writes_its_base_and_summed_damage_and_resets_the_combined_average() {
    let mut rig = Rig::spell(&[
        ("FireMin", ModValue::Number(10.0)),
        ("FireMax", ModValue::Number(20.0)),
    ]);
    rig.run(None).unwrap();
    for (stat, value) in [
        (HandStat::FireMinBase, 10.0),
        (HandStat::FireMaxBase, 20.0),
        (HandStat::FireSummedMinBase, 10.0),
        (HandStat::FireSummedMaxBase, 20.0),
        (HandStat::FireStoredCombinedAvg, 0.0),
        (HandStat::PhysicalMinBase, 0.0),
        (HandStat::PhysicalSummedMaxBase, 0.0),
    ] {
        assert_eq!(bits(rig.stat(stat)), bits(Some(value)), "{stat:?}");
    }
    let stats = rig.state.stats(PLAYER).unwrap();
    assert_eq!(stats.get(OutStat::ReservationDpsMultiplier), Some(1.0));
}

#[test]
fn the_reservation_multiplier_reads_the_enemys_life_reservation() {
    let mut rig = Rig::spell(&[]);
    rig.actor_mod(ActorRef::Enemy, base("LifeReservationPercent", 20.0));
    rig.run(None).unwrap();
    let stats = rig.state.stats(PLAYER).unwrap();
    assert_eq!(stats.get(OutStat::ReservationDpsMultiplier), Some(1.25));
}

#[test]
fn an_attack_hand_adds_its_weapon_bonus_and_added_damage_times_the_base_multiplier() {
    let mut weapon = WeaponSource::default();
    weapon.damage[DamageType::Physical].min = Some(4.0);
    weapon.damage[DamageType::Physical].max = Some(8.0);
    weapon
        .extra
        .insert("PhysicalBonusMin".into(), ModValue::Number(1.0));
    let mut rig = Rig::attack(weapon);
    rig.skill_mod(base("PhysicalMin", 2.0))
        .skill_mod(base("PhysicalMax", 3.0))
        .skill_mod(modifier("AddedDamage", ModKind::Inc, 50.0))
        .actor_mod(ActorRef::Enemy, base("SelfPhysicalMax", 1.0));
    let calc = rig.state.skill_calc(&rig.skill).unwrap().clone();
    let calc = calc.with_base_multiplier(Some(1.5));
    let budget = &mut rig.budget;
    rig.state.set_skill_calc(&rig.skill, calc, budget).unwrap();
    rig.run(Some(Hand::MainHand)).unwrap();
    let min = (4.0 + 1.0 + 2.0 * 1.5) * 1.5;
    let max = (8.0 + 0.0 + 4.0 * 1.5) * 1.5;
    assert_eq!(bits(rig.hand(HandStat::PhysicalMinBase)), bits(Some(min)));
    assert_eq!(bits(rig.hand(HandStat::PhysicalMaxBase)), bits(Some(max)));
}

#[test]
fn the_base_multiplier_falls_back_to_skill_data_then_one() {
    for (multiplier, want) in [(Some(ModValue::Str("2".into())), 20.0), (None, 10.0)] {
        let mut data = vec![("ColdMin", ModValue::Number(10.0))];
        data.extend(multiplier.map(|value| ("baseMultiplier", value)));
        let mut rig = Rig::spell(&data);
        rig.run(None).unwrap();
        assert_eq!(rig.stat(HandStat::ColdMinBase), Some(want));
    }
    let mut rig = Rig::spell(&[("baseMultiplier", ModValue::Bool(true))]);
    let got = rig.run(None);
    assert!(
        matches!(
            got,
            Err(CalcError::NotANumber {
                stat: "baseMultiplier",
                ..
            })
        ),
        "{got:?}"
    );
}

#[test]
fn a_source_value_that_is_not_a_number_is_an_error() {
    let mut rig = Rig::spell(&[("LightningBonusMax", ModValue::Bool(true))]);
    let got = rig.run(None);
    assert!(
        matches!(
            got,
            Err(CalcError::NotANumber {
                stat: "source bonus damage",
                ..
            })
        ),
        "{got:?}"
    );
}

#[test]
fn summed_base_damage_converts_then_gains_from_the_pass_gain_table() {
    let mut rig = Rig::spell(&[
        ("PhysicalMin", ModValue::Number(10.0)),
        ("PhysicalMax", ModValue::Number(10.0)),
    ]);
    let mut sums = ConversionSums::default();
    sums.global[DamageType::Physical][DamageType::Cold] = 50.0;
    rig.conversion(&sums)
        .skill_mod(base("PhysicalDamageGainAsFire", 20.0))
        .skill_mod(flag("DamageGainIsOnlyCold"));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::PhysicalSummedMinBase), Some(5.0));
    assert_eq!(rig.stat(HandStat::ColdSummedMinBase), Some(5.0 + 5.0 * 0.2));
    assert_eq!(rig.stat(HandStat::FireSummedMinBase), Some(0.0));
}

#[test]
fn a_pass_without_a_conversion_table_is_an_error() {
    let (state, budget, skill) = new_state(&SPELL, &[]);
    let mut rig = Rig {
        state,
        budget,
        skill,
    };
    let got = rig.run(None);
    assert!(matches!(got, Err(CalcError::NoConversionTable)), "{got:?}");
}

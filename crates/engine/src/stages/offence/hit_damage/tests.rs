use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::calc::conversion::{ConversionMatrix, ConversionSums};
use tc_core::model::{Modifier, VarId};
use tc_core::stats::Hand;
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::offence::{AttackHands, PassList};
use crate::test_data::DATA;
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

/// The pass stats offence writes before hit damage, as a plain pass leaves them.
const ENTRY: [(HandStat, f64); 7] = [
    (HandStat::CritChance, 25.0),
    (HandStat::CritMultiplier, 2.0),
    (HandStat::ScaledDamageEffect, 1.0),
    (HandStat::FistOfWarDamageEffect, 1.0),
    (HandStat::AncestralCallDamageEffect, 1.0),
    (HandStat::AncestralEmpowermentDamageEffect, 1.0),
    (HandStat::AncestralEmpowermentCombinedDamageEffect, 1.0),
];

fn new_state(
    id: &str,
    flags: &[&str],
    data: &[(&str, ModValue)],
) -> (State, RequestBudget, SkillRef) {
    let mut budget = RequestBudget::default();
    let mut state = State::new(Precision::new(2).unwrap());
    for actor in [PLAYER, ActorRef::Enemy] {
        state.add_actor(actor, &mut budget).unwrap();
    }
    let skill = state
        .add_skill(PLAYER, SkillId::new(id).unwrap(), &mut budget)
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
    /// A player skill with `flags` and `data`, the warcry effect set and no conversion.
    fn new(flags: &[&str], data: &[(&str, ModValue)]) -> Self {
        Self::of_skill("Probe", flags, data)
    }

    /// The rig of the skill `id`.
    fn of_skill(id: &str, flags: &[&str], data: &[(&str, ModValue)]) -> Self {
        let (state, budget, skill) = new_state(id, flags, data);
        let mut rig = Self {
            state,
            budget,
            skill,
        };
        rig.actor_stat(OutStat::OffensiveWarcryEffect, 1.0);
        rig.with_ctx(None, |ctx, _| {
            ctx.set_conversion(PLAYER, ConversionMatrix::default())
                .unwrap();
        });
        rig
    }

    /// The rig of an attack whose main hand holds `weapon`, its entry stats written.
    fn attack(weapon: WeaponSource, data: &[(&str, ModValue)]) -> Self {
        let mut rig = Self::new(&ATTACK, data);
        let skill = rig.skill.clone();
        rig.with_ctx(None, |ctx, _| {
            for hand in Hand::ALL {
                ctx.add_hand(PLAYER, hand).unwrap();
            }
            let passes = PassList::Attack(AttackHands::MainHand);
            let sources = [Some(weapon), None];
            ctx.set_passes(PLAYER, &skill, passes, sources).unwrap();
        });
        rig.entry(Some(Hand::MainHand));
        rig
    }

    fn spell(data: &[(&str, ModValue)]) -> Self {
        let mut rig = Self::new(&SPELL, data);
        rig.entry(None);
        rig
    }

    fn entry(&mut self, hand: Option<Hand>) {
        for (stat, value) in ENTRY {
            self.pass_stat(hand, stat, value);
        }
    }

    fn actor_stat(&mut self, stat: OutStat, value: f64) {
        let budget = &mut self.budget;
        self.state.set_stat(PLAYER, stat, value, budget).unwrap();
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

    fn pass_stat(&mut self, hand: Option<Hand>, stat: HandStat, value: f64) -> &mut Self {
        let skill = self.skill.clone();
        self.with_ctx(hand, |ctx, _| {
            let at = OffenceAt {
                actor: PLAYER,
                skill,
                hand,
            };
            ctx.set_pass_stat(&at, stat, value).unwrap();
        });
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
        let stage = stage(BuffMode::Effective, HitDamageConfig::default());
        let invocation = invocation(&stage, &self.skill, hand);
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, &stage, &invocation);
        run(&mut ctx, &invocation)
    }

    fn run_with(&mut self, stage: &HitDamage<'_>, hand: Option<Hand>) -> Result<(), CalcError> {
        let invocation = invocation(stage, &self.skill, hand);
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, stage, &invocation);
        stage.run(&mut ctx, &invocation)
    }

    fn run(&mut self, hand: Option<Hand>) -> Result<(), CalcError> {
        self.run_with(
            &stage(BuffMode::Effective, HitDamageConfig::default()),
            hand,
        )
    }

    fn stat(&self, stat: HandStat) -> Option<f64> {
        let out = OutStat::from_pob(stat.pob_name()).unwrap();
        self.state.stats(PLAYER).unwrap().get(out)
    }

    fn hand(&self, stat: HandStat) -> Option<f64> {
        let stats = self.state.stats(PLAYER).unwrap();
        stats.hand(Hand::MainHand, stat)
    }

    fn skill_flag(&mut self, name: &str) -> bool {
        let skill = self.skill.clone();
        self.with_ctx(None, |ctx, _| {
            let mods = Mods::skill(ctx, &skill).unwrap();
            let names = [ModName::from_pob(name)];
            mods.flag(ctx, CfgSel::Nil, &names).unwrap()
        })
    }

    fn crit_condition(&self, hand: Option<Hand>) -> Option<bool> {
        let calc = self.state.skill_calc(&self.skill).unwrap();
        let cfg = match hand {
            Some(hand) => calc.hand_cfg(hand).unwrap(),
            None => calc.cfg(),
        };
        let var = VarId::from_pob("CriticalStrike");
        cfg.skill_conditions()
            .find(|(held, _)| **held == var)
            .map(|(_, value)| value)
    }
}

fn invocation(stage: &HitDamage<'_>, skill: &SkillRef, hand: Option<Hand>) -> InvocationId {
    InvocationId {
        stage: stage.id(),
        actor: PLAYER,
        skill: Some(skill.clone()),
        hand,
        pass: PassKind::Main,
        occurrence: NonZeroU32::MIN,
    }
}

fn stage(mode: BuffMode, config: HitDamageConfig) -> HitDamage<'static> {
    HitDamage::new(&DATA, mode, config).unwrap()
}

fn fire_spell() -> Rig {
    Rig::spell(&[
        ("FireMin", ModValue::Number(10.0)),
        ("FireMax", ModValue::Number(20.0)),
    ])
}

#[test]
fn a_spell_hits_with_its_crit_and_non_crit_rolls_against_the_enemy() {
    let mut rig = fire_spell();
    rig.skill_mod(modifier("Damage", ModKind::Inc, 50.0));
    rig.run(None).unwrap();
    let want = [
        (HandStat::FireMinBase, 10.0),
        (HandStat::FireMaxBase, 20.0),
        (HandStat::FireSummedMinBase, 10.0),
        (HandStat::FireSummedMaxBase, 20.0),
        (HandStat::FireCritMin, 30.0),
        (HandStat::FireCritMax, 60.0),
        (HandStat::FireCritAverage, 45.0),
        (HandStat::FireStoredCritAvg, 45.0),
        (HandStat::FireMin, 15.0),
        (HandStat::FireMax, 30.0),
        (HandStat::FireHitAverage, 22.5),
        (HandStat::FireStoredHitMin, 15.0),
        (
            HandStat::FireStoredCombinedAvg,
            45.0 * 0.25 + 22.5 * (1.0 - 0.25),
        ),
        (HandStat::FireEffMult, 1.0),
        (HandStat::TotalMin, 15.0),
        (HandStat::TotalMax, 30.0),
        (HandStat::AllMult, 1.0),
        (HandStat::PhysicalMin, 0.0),
        (HandStat::PhysicalHitAverage, 0.0),
        (HandStat::PhysicalStoredCombinedAvg, 0.0),
    ];
    for (stat, value) in want {
        assert_eq!(bits(rig.stat(stat)), bits(Some(value)), "{stat:?}");
    }
    assert_eq!(rig.stat(HandStat::PhysicalEffMult), None);
    let stats = rig.state.stats(PLAYER).unwrap();
    assert_eq!(stats.get(OutStat::ReservationDpsMultiplier), Some(1.0));
    assert!(rig.skill_flag("Condition:FireHasDamage"));
    assert!(!rig.skill_flag("Condition:PhysicalHasDamage"));
    assert!(rig.skill_flag("Condition:FireIsHighestDamageType"));
    assert_eq!(rig.crit_condition(None), Some(false));
    let call = rig.state.offence_call(PLAYER).unwrap().unwrap();
    let averages = HitAverages {
        hit: 22.5,
        crit: 45.0,
    };
    assert_eq!(call.hit_averages(), Some(averages));
}

#[test]
fn the_reservation_multiplier_reads_the_enemys_life_reservation() {
    let mut rig = fire_spell();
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
    let mut rig = Rig::attack(weapon, &[("baseMultiplier", ModValue::Number(1.5))]);
    rig.skill_mod(base("PhysicalMin", 2.0))
        .skill_mod(base("PhysicalMax", 3.0))
        .skill_mod(modifier("AddedDamage", ModKind::Inc, 50.0))
        .actor_mod(ActorRef::Enemy, base("SelfPhysicalMax", 1.0));
    rig.run(Some(Hand::MainHand)).unwrap();
    let min = (4.0 + 1.0 + 2.0 * 1.5) * 1.5;
    let max = (8.0 + 0.0 + 4.0 * 1.5) * 1.5;
    assert_eq!(bits(rig.hand(HandStat::PhysicalMinBase)), bits(Some(min)));
    assert_eq!(bits(rig.hand(HandStat::PhysicalMaxBase)), bits(Some(max)));
    assert_eq!(rig.crit_condition(Some(Hand::MainHand)), Some(false));
    assert_eq!(rig.crit_condition(None), None);
}

/// `ColdMinBase` of a spell of the skill `id` at `level` with the stat set `stat_set`, whose
/// skill data holds 10 cold damage and a base multiplier of 3.
fn cold_min_base(id: &str, level: Option<u32>, stat_set: Option<u32>) -> Result<f64, CalcError> {
    let data = [
        ("ColdMin", ModValue::Number(10.0)),
        ("baseMultiplier", ModValue::Number(3.0)),
    ];
    let mut rig = Rig::of_skill(id, &SPELL, &data);
    rig.entry(None);
    let mut calc = rig.state.skill_calc(&rig.skill).unwrap().clone();
    calc.level = level;
    calc.stat_set = stat_set;
    let budget = &mut rig.budget;
    rig.state.set_skill_calc(&rig.skill, calc, budget).unwrap();
    rig.run(None)?;
    Ok(rig.stat(HandStat::ColdMinBase).unwrap())
}

fn is(got: &Result<f64, CalcError>, want: f64) -> bool {
    matches!(got, Ok(got) if got.total_cmp(&want).is_eq())
}

#[test]
fn the_base_multiplier_is_the_granted_levels_and_needs_a_level_where_levels_differ() {
    let got =
        [Some(2), None, Some(999)].map(|level| cold_min_base("AnchorDropPlayer", level, Some(1)));
    assert!(is(&got[0], 10.0 * 6.37), "{got:?}");
    assert!(matches!(got[1], Err(CalcError::NoSkillLevel)), "{got:?}");
    assert!(matches!(got[2], Err(CalcError::NoSkillLevel)), "{got:?}");
}

#[test]
fn the_active_stat_sets_level_overrides_the_skill_levels_base_multiplier() {
    let spear = |stat_set| cold_min_base("ExplosiveSpearPlayer", Some(2), stat_set);
    let got = [Some(2), Some(1), Some(9), None].map(spear);
    assert!(is(&got[0], 10.0 * 1.49), "{got:?}");
    assert!(is(&got[1], 10.0 * 0.55), "{got:?}");
    assert!(is(&got[2], 10.0 * 0.55), "{got:?}");
    assert!(matches!(got[3], Err(CalcError::NoStatSet)), "{got:?}");
    let any_level = cold_min_base("ExplosiveSpearPlayer", None, Some(2));
    assert!(
        matches!(any_level, Err(CalcError::NoSkillLevel)),
        "{any_level:?}"
    );
}

#[test]
fn a_base_multiplier_only_in_the_stat_set_applies_to_that_set_alone() {
    let locus = |stat_set| cold_min_base("FrozenLocusPlayer", Some(2), stat_set);
    let got = [Some(2), Some(1)].map(locus);
    assert!(is(&got[0], 10.0 * 1.65), "{got:?}");
    assert!(is(&got[1], 10.0 * 3.0), "{got:?}");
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
fn a_type_that_cannot_deal_damage_or_a_skill_that_does_not_hit_writes_zero_hits() {
    let mut rig = fire_spell();
    rig.skill_mod(flag("DealNoFire"));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireSummedMinBase), Some(10.0));
    assert_eq!(rig.stat(HandStat::FireMin), Some(0.0));
    assert_eq!(rig.stat(HandStat::FireCritAverage), Some(0.0));
    assert_eq!(rig.stat(HandStat::FireStoredHitAvg), None);
    assert_eq!(rig.stat(HandStat::FireEffMult), None);
    assert_eq!(rig.stat(HandStat::PhysicalStoredHitAvg), Some(0.0));
    assert!(rig.skill_flag("Condition:PhysicalIsHighestDamageType"));
    let mut rig = Rig::new(&["spell"], &[("FireMin", ModValue::Number(10.0))]);
    rig.entry(None);
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireMin), Some(0.0));
    assert_eq!(rig.stat(HandStat::AllMult), None);
}

#[test]
fn lucky_flags_apply_to_their_inner_pass_and_type_only() {
    let lightning = [
        ("LightningMin", ModValue::Number(10.0)),
        ("LightningMax", ModValue::Number(40.0)),
    ];
    let lucky = 10.0 / 3.0 + 2.0 * 40.0 / 3.0;
    let average = |is_lucky| if is_lucky { lucky } else { 25.0 };
    for (flag_name, crit_lucky, hit_lucky) in [
        ("LuckyHits", true, true),
        ("LightningNoCritLucky", false, true),
        ("CritLucky", true, false),
        ("ElementalLuckHits", true, true),
    ] {
        let mut rig = Rig::spell(&lightning);
        rig.skill_mod(flag(flag_name))
            .pass_stat(None, HandStat::CritMultiplier, 1.0);
        rig.run(None).unwrap();
        let crit = rig.stat(HandStat::LightningCritAverage);
        assert_eq!(bits(crit), bits(Some(average(crit_lucky))), "{flag_name}");
        let hit = rig.stat(HandStat::LightningHitAverage);
        assert_eq!(bits(hit), bits(Some(average(hit_lucky))), "{flag_name}");
    }
    let mut rig = Rig::spell(&lightning);
    rig.skill_mod(base("LuckyHitsChance", 30.0))
        .skill_mod(base("LightningLuckyHitsChance", 20.0));
    rig.run(None).unwrap();
    let want = 25.0 * (1.0 - 0.5) + lucky * 0.5;
    assert_eq!(
        bits(rig.stat(HandStat::LightningHitAverage)),
        bits(Some(want))
    );
}

#[test]
fn damage_effects_and_the_warcry_effect_scale_every_hit() {
    let mut rig = fire_spell();
    rig.pass_stat(None, HandStat::ScaledDamageEffect, 1.5)
        .pass_stat(None, HandStat::FistOfWarDamageEffect, 2.0);
    rig.actor_stat(OutStat::OffensiveWarcryEffect, 3.0);
    rig.actor_stat(OutStat::MaxOffensiveWarcryEffect, 5.0);
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::AllMult), Some(9.0));
    assert_eq!(rig.stat(HandStat::FireMin), Some(90.0));
    rig.skill_mod(flag("Condition:WarcryMaxHit"));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::AllMult), Some(15.0));
}

#[test]
fn outside_effective_mode_the_enemy_does_not_mitigate() {
    let mut rig = fire_spell();
    rig.actor_mod(ActorRef::Enemy, base("FireResist", 50.0));
    let unbuffed = stage(BuffMode::Unbuffed, HitDamageConfig::default());
    rig.run_with(&unbuffed, None).unwrap();
    assert_eq!(rig.stat(HandStat::FireMin), Some(10.0));
    assert_eq!(rig.stat(HandStat::FireEffMult), None);
}

#[test]
fn resistances_take_penetration_damage_taken_and_the_configs_maximum() {
    let mut rig = fire_spell();
    let taken = |name| modifier(name, ModKind::Inc, 10.0);
    rig.actor_mod(ActorRef::Enemy, base("FireResist", 60.0))
        .actor_mod(ActorRef::Enemy, base("ElementalResist", 30.0))
        .actor_mod(ActorRef::Enemy, taken("DamageTaken"))
        .actor_mod(ActorRef::Enemy, taken("ElementalDamageTaken"))
        .skill_mod(base("FirePenetration", 15.0))
        .skill_mod(base("ElementalPenetration", 5.0));
    rig.run(None).unwrap();
    let eff = (1.0 + 20.0 / 100.0) * 1.0 * (1.0 - 55.0 / 100.0);
    assert_eq!(bits(rig.stat(HandStat::FireEffMult)), bits(Some(eff)));
    let mut config = HitDamageConfig::default();
    config.enemy_resists[DamageType::Fire] = Some(85.0);
    rig.run_with(&stage(BuffMode::Effective, config), None)
        .unwrap();
    let eff = (1.0 + 20.0 / 100.0) * 1.0 * (1.0 - 65.0 / 100.0);
    assert_eq!(bits(rig.stat(HandStat::FireEffMult)), bits(Some(eff)));
}

#[test]
fn an_override_your_resistance_or_an_ignored_resistance_replace_the_enemys() {
    let mut rig = fire_spell();
    let resist_override = modifier("FireResist", ModKind::Override, 20.0);
    rig.actor_mod(ActorRef::Enemy, base("FireResist", 50.0))
        .actor_mod(ActorRef::Enemy, resist_override);
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireEffMult), Some(0.8));
    let mut rig = fire_spell();
    rig.actor_mod(PLAYER, flag("EnemyFireResistEqualToYours"));
    let budget = &mut rig.budget;
    rig.state
        .set_stat(PLAYER, OutStat::FireResist, -10.0, budget)
        .unwrap();
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireEffMult), Some(1.1));
    let mut rig = fire_spell();
    rig.actor_mod(ActorRef::Enemy, base("FireResist", 50.0))
        .skill_mod(flag("IgnoreElementalResistances"));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireEffMult), Some(1.0));
}

#[test]
fn hits_may_use_the_lowest_elemental_resistance_and_its_penetration() {
    let mut rig = fire_spell();
    rig.actor_mod(ActorRef::Enemy, base("FireResist", 50.0))
        .actor_mod(ActorRef::Enemy, base("ColdResist", 20.0))
        .actor_mod(ActorRef::Enemy, base("LightningResist", 30.0))
        .skill_mod(base("FirePenetration", 30.0))
        .skill_mod(base("ColdPenetration", 10.0))
        .skill_mod(flag("ElementalDamageUsesLowestResistance"));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireEffMult), Some(0.9));
}

#[test]
fn inverted_resistance_and_ignoring_non_negative_resistance_follow_the_rule() {
    let mut rig = fire_spell();
    rig.actor_mod(ActorRef::Enemy, base("FireResist", 40.0))
        .skill_mod(modifier("HitsInvertEleResChance", ModKind::Chance, 0.5));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireEffMult), Some(1.0));
    rig.actor_mod(PLAYER, flag("IgnoreNonNegativeEleRes"));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireEffMult), Some(1.2));
    rig.skill_mod(flag("CannotElePenIgnore"));
    rig.run(None).unwrap();
    assert_eq!(rig.stat(HandStat::FireEffMult), Some(1.0));
}

#[test]
fn physical_hits_meet_armour_and_physical_damage_reduction() {
    let mut rig = Rig::spell(&[
        ("PhysicalMin", ModValue::Number(100.0)),
        ("PhysicalMax", ModValue::Number(100.0)),
    ]);
    rig.pass_stat(None, HandStat::CritMultiplier, 1.0)
        .actor_mod(ActorRef::Enemy, base("Armour", 1000.0))
        .actor_mod(ActorRef::Enemy, base("PhysicalDamageReduction", 10.0))
        .skill_mod(base("ChanceToIgnoreEnemyArmour", 50.0));
    rig.run(None).unwrap();
    // 1000 armour against a 100 hit at ratio 10 prevents 50%, half of it ignored.
    let eff = 1.0 - (10.0 + 50.0 * 0.5) / 100.0;
    assert_eq!(bits(rig.stat(HandStat::PhysicalEffMult)), bits(Some(eff)));
    rig.skill_mod(base("ChanceToIgnoreEnemyPhysicalDamageReduction", 40.0));
    let config = HitDamageConfig {
        ignore_chance_mode: IgnoreChanceMode::Max,
        ..HitDamageConfig::default()
    };
    rig.run_with(&stage(BuffMode::Effective, config), None)
        .unwrap();
    assert_eq!(rig.stat(HandStat::PhysicalEffMult), Some(1.0));
}

#[test]
fn breaking_armour_below_zero_to_its_maximum_is_reported_for_physical_hits_only() {
    let mut rig = fire_spell();
    rig.actor_mod(PLAYER, flag("Condition:CanArmourBreakBelowZero"))
        .actor_mod(ActorRef::Enemy, flag("Condition:ArmourBrokenBelowZeroMax"))
        .pass_stat(None, HandStat::CritMultiplier, 1.0);
    rig.run(None).unwrap();
    assert!(rig.state.diagnostics().is_empty());
    let mut rig = Rig::spell(&[("PhysicalMin", ModValue::Number(10.0))]);
    rig.actor_mod(PLAYER, flag("Condition:CanArmourBreakBelowZero"))
        .actor_mod(ActorRef::Enemy, flag("Condition:ArmourBrokenBelowZeroMax"));
    rig.run(None).unwrap();
    let kinds: Vec<_> = rig.state.diagnostics().iter().map(|d| &d.kind).collect();
    let mechanic = enemy::ARMOUR_BREAK_BELOW_ZERO;
    assert_eq!(kinds, [&crate::DiagnosticKind::Unsupported { mechanic }]);
}

#[test]
fn elemental_equilibrium_sets_the_enemys_hit_by_conditions_unless_ignored() {
    let hit_by_cold = VarId::from_pob("HitByColdDamage");
    let hit_by_fire = VarId::from_pob("HitByFireDamage");
    for (equilibrium, cold_after) in [
        (Equilibrium::CountsHitDamage, false),
        (Equilibrium::IgnoresHitDamage, true),
    ] {
        let mut rig = fire_spell();
        rig.skill_mod(flag("ElementalEquilibrium"));
        rig.with_ctx(None, |ctx, _| {
            ctx.set_condition(ActorRef::Enemy, hit_by_cold, true)
                .unwrap();
        });
        let config = HitDamageConfig {
            equilibrium,
            ..HitDamageConfig::default()
        };
        rig.run_with(&stage(BuffMode::Effective, config), None)
            .unwrap();
        let state = &rig.state;
        let enemy = ActorRef::Enemy;
        assert_eq!(state.condition(enemy, &hit_by_fire).unwrap(), !cold_after);
        assert_eq!(state.condition(enemy, &hit_by_cold).unwrap(), cold_after);
    }
}

#[test]
fn the_highest_damage_type_flag_is_skipped_under_its_override() {
    let mut rig = fire_spell();
    rig.skill_mod(flag("IsHighestDamageTypeOVERRIDE"));
    rig.run(None).unwrap();
    assert!(rig.skill_flag("Condition:FireHasDamage"));
    assert!(!rig.skill_flag("Condition:FireIsHighestDamageType"));
}

#[test]
fn a_pass_without_its_entry_state_or_conversion_table_is_an_error() {
    let mut rig = Rig::new(&SPELL, &[("FireMin", ModValue::Number(1.0))]);
    let got = rig.run(None);
    assert!(
        matches!(
            got,
            Err(CalcError::NotANumber {
                stat: "ScaledDamageEffect",
                ..
            })
        ),
        "{got:?}"
    );
    let (state, budget, skill) = new_state("Probe", &SPELL, &[]);
    let mut rig = Rig {
        state,
        budget,
        skill,
    };
    let got = rig.run(None);
    assert!(matches!(got, Err(CalcError::NoConversionTable)), "{got:?}");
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

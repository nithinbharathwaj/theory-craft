use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{Modifier, OutputName, TagKind};
use tc_moddb::{Precision, QueryCfg};

use super::*;
use crate::offence::{AttackHands, PassList};
use crate::test_data::DATA;
use crate::{PassKind, SkillCalc, SkillData, SkillFlags, SkillId, State, WeaponSource};

const PLAYER: ActorRef = ActorRef::Player;

struct Rig {
    state: State,
    budget: RequestBudget,
    skill: SkillRef,
}

fn modifier(name: &str, kind: ModKind, value: f64, tags: &[TagKind]) -> Modifier {
    let built = NewMod::new(name, kind, value);
    tags.iter()
        .fold(built, |built, tag| built.tag(tag.clone()))
        .build()
}

fn flag(name: &str) -> Modifier {
    NewMod::new(name, ModKind::Flag, true).build()
}

fn actors(budget: &mut RequestBudget) -> State {
    let mut state = State::new(Precision::new(2).unwrap());
    for actor in [PLAYER, ActorRef::Enemy] {
        state.add_actor(actor, budget).unwrap();
    }
    state
        .link(PLAYER, ActorLink::Enemy, ActorRef::Enemy, budget)
        .unwrap();
    state
}

impl Rig {
    fn new(id: &str, flags: &[&str], data: &[(&str, ModValue)]) -> Self {
        let mut budget = RequestBudget::default();
        let mut state = actors(&mut budget);
        state
            .set_stat(PLAYER, OutStat::Life, 100.0, &mut budget)
            .unwrap();
        let skill = state
            .add_skill(PLAYER, SkillId::new(id).unwrap(), &mut budget)
            .unwrap();
        let entries: BTreeMap<Box<str>, ModValue> = data
            .iter()
            .map(|(key, value)| (Box::from(*key), value.clone()))
            .collect();
        let hand = |own: &str| {
            let mut cfg = QueryCfg::table();
            cfg.set_skill_condition(VarId::from_pob(own), true);
            flags.contains(&"attack").then_some(cfg)
        };
        let calc = SkillCalc::new(
            SkillFlags::from_iter(flags.iter().copied()),
            SkillData::try_from(entries).unwrap(),
            QueryCfg::table(),
            [hand("MainHandAttack"), hand("OffHandAttack")],
        );
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        Self {
            state,
            budget,
            skill,
        }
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

    fn actor_stat(&mut self, stat: OutStat, value: f64) -> &mut Self {
        let budget = &mut self.budget;
        self.state.set_stat(PLAYER, stat, value, budget).unwrap();
        self
    }

    fn output(&mut self, name: &str, value: f64) -> &mut Self {
        let id = self.state.actor_id(PLAYER).unwrap();
        let world = self.state.world_mut();
        let name = OutputName::from_pob(name);
        world.set_stat(id, name, value, &mut self.budget).unwrap();
        self
    }

    fn mechanics(&self) -> Vec<&'static str> {
        (self.state.diagnostics().iter())
            .filter_map(|diagnostic| match diagnostic.kind {
                crate::DiagnosticKind::Unsupported { mechanic } => Some(mechanic),
                _ => None,
            })
            .collect()
    }

    fn run(&mut self, stage: &dyn Stage, hand: Option<Hand>) -> Result<(), CalcError> {
        self.with_ctx(stage, hand, |ctx, invocation| stage.run(ctx, invocation))
    }

    fn with_ctx<T>(
        &mut self,
        stage: &dyn Stage,
        hand: Option<Hand>,
        run: impl FnOnce(&mut StageCtx<'_>, &InvocationId) -> T,
    ) -> T {
        let invocation = InvocationId {
            stage: stage.id(),
            actor: PLAYER,
            skill: Some(self.skill.clone()),
            hand,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut self.state, &mut self.budget, stage, &invocation);
        run(&mut ctx, &invocation)
    }

    fn hands(&mut self, hands: AttackHands, rates: [f64; 2]) -> &mut Self {
        let weapons = rates.map(|rate| WeaponSource {
            attack_rate: Some(rate),
            ..WeaponSource::default()
        });
        self.weapons(hands, weapons)
    }

    fn weapons(&mut self, hands: AttackHands, weapons: [WeaponSource; 2]) -> &mut Self {
        let skill = self.skill.clone();
        let sources = weapons.map(Some);
        self.with_ctx(&stage(), None, |ctx, _| {
            for hand in Hand::ALL {
                ctx.add_hand(PLAYER, hand).unwrap();
            }
            let passes = PassList::Attack(hands);
            ctx.set_passes(PLAYER, &skill, passes, sources).unwrap();
        });
        self
    }

    fn stat(&self, stat: OutStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().get(stat)
    }

    fn hand(&self, hand: Hand, stat: HandStat) -> Option<f64> {
        self.state.stats(PLAYER).unwrap().hand(hand, stat)
    }

    fn skill_sum(&mut self, name: &str, hand: Option<Hand>) -> f64 {
        let skill = self.skill.clone();
        self.with_ctx(&stage(), None, |ctx, _| {
            let mods = Mods::skill(ctx, &skill).unwrap();
            let cfg = hand.map_or(CfgSel::Nil, |hand| CfgSel::Hand(&skill, hand));
            mods.sum(ctx, ModKind::Base, cfg, &names([name])).unwrap()
        })
    }
}

fn stage() -> HitChanceSpeed<'static> {
    HitChanceSpeed::new(&DATA, BuffMode::Effective)
}

const ATTACK: [&str; 2] = ["attack", "weapon1Attack"];
const DUAL: [&str; 2] = ["attack", "bothWeaponAttack"];

#[test]
fn a_spell_casts_at_its_granted_cast_time_and_counts_spell_block() {
    // FireballPlayer's cast time is 1.2 s.
    let mut rig = Rig::new("FireballPlayer", &[], &[]);
    let block = modifier("BlockChance", ModKind::Base, 25.0, &[]);
    rig.actor_mod(ActorRef::Enemy, block);
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::Speed), Some(1.0 / 1.2));
    assert_eq!(rig.stat(OutStat::CastRate), Some(1.0 / 1.2));
    assert_eq!(rig.stat(OutStat::Time), Some(time_of(1.0 / 1.2)));
    assert_eq!(rig.stat(OutStat::Repeats), Some(1.0));
    assert_eq!(rig.stat(OutStat::AccuracyHitChance), Some(100.0));
    assert_eq!(rig.stat(OutStat::EnemyBlockChance), Some(25.0));
    assert_eq!(rig.stat(OutStat::HitChance), Some(75.0));
    let stats = rig.state.stats(PLAYER).unwrap();
    assert_eq!(stats.flag(OutStat::EnemyHasSpellBlock), Some(true));
    assert_eq!(rig.stat(OutStat::AccuracyHitChanceUncapped), None);
}

#[test]
fn accuracy_above_life_sets_the_pass_condition() {
    let mut rig = Rig::new("FireballPlayer", &[], &[]);
    let tag = condition("SkillAccRatingHigherThanMaxLife");
    rig.skill_mod(modifier("Accuracy", ModKind::Base, 150.0, &[]))
        .skill_mod(modifier("Probe", ModKind::Base, 1.0, &[tag]));
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::Accuracy), Some(150.0));
    assert_eq!(rig.skill_sum("Probe", None), 1.0);
}

#[test]
fn dual_wield_hands_hit_and_attack_from_their_own_weapons() {
    // pass-dual-wield-maces-warrior-l50: 336 accuracy at 2 m against 1175 evasion hits 61%;
    // a Wooden Club attacks at 1.45 and a Jade Club at 1.4.
    let mut rig = Rig::new("BoneshatterPlayer", &DUAL, &[]);
    let distance = modifier("Multiplier:enemyDistance", ModKind::Base, 20.0, &[]);
    rig.skill_mod(modifier("Accuracy", ModKind::Base, 336.0, &[]))
        .actor_mod(
            ActorRef::Enemy,
            modifier("Evasion", ModKind::Base, 1175.0, &[]),
        )
        .actor_mod(PLAYER, distance)
        .hands(AttackHands::Both, [1.45, 1.4]);
    for hand in Hand::ALL {
        rig.run(&stage(), Some(hand)).unwrap();
    }
    for (hand, speed) in [(Hand::MainHand, 1.45), (Hand::OffHand, 1.4)] {
        assert_eq!(rig.hand(hand, HandStat::AccuracyHitChance), Some(61.0));
        assert_eq!(rig.hand(hand, HandStat::HitChance), Some(61.0));
        assert_eq!(rig.hand(hand, HandStat::Speed), Some(speed));
        assert_eq!(rig.hand(hand, HandStat::Time), Some(1.0 / speed));
        assert_eq!(rig.hand(hand, HandStat::Repeats), Some(1.0));
    }
    assert_eq!(rig.stat(OutStat::Speed), None);
}

#[test]
fn the_off_hand_takes_the_main_hands_accuracy_when_the_mastery_says_so() {
    let mut rig = Rig::new("BoneshatterPlayer", &DUAL, &[]);
    let off_hand = condition("OffHandAttack");
    rig.skill_mod(modifier("Accuracy", ModKind::Base, 100.0, &[]))
        .skill_mod(modifier("Accuracy", ModKind::Base, 50.0, &[off_hand]))
        .hands(AttackHands::Both, [1.0, 1.0]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    rig.run(&stage(), Some(Hand::OffHand)).unwrap();
    assert_eq!(rig.hand(Hand::OffHand, HandStat::Accuracy), Some(150.0));
    rig.skill_mod(flag("Condition:OffHandAccuracyIsMainHandAccuracy"))
        .hands(AttackHands::Both, [1.0, 1.0]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    rig.run(&stage(), Some(Hand::OffHand)).unwrap();
    assert_eq!(rig.hand(Hand::OffHand, HandStat::Accuracy), Some(100.0));
}

#[test]
fn hit_chance_above_100_writes_the_uncapped_chance_and_adds_the_excess_for_the_hand() {
    let mut rig = Rig::new("BoneshatterPlayer", &ATTACK, &[]);
    rig.skill_mod(modifier("Accuracy", ModKind::Base, 1000.0, &[]))
        .skill_mod(flag("Condition:HitChanceCanExceed100"))
        .hands(AttackHands::MainHand, [1.0, 1.0]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    let main = |stat| rig.hand(Hand::MainHand, stat);
    assert_eq!(main(HandStat::AccuracyHitChance), Some(100.0));
    assert_eq!(main(HandStat::AccuracyHitChanceUncapped), Some(125.0));
    let excess = "Multiplier:ExcessHitChance";
    assert_eq!(rig.skill_sum(excess, Some(Hand::MainHand)), 25.0);
    assert_eq!(rig.skill_sum(excess, None), 0.0);
}

#[test]
fn an_enemy_that_cannot_block_attacks_or_evade_neither_blocks_nor_evades() {
    let mut rig = Rig::new("BoneshatterPlayer", &ATTACK, &[]);
    let enemy = ActorRef::Enemy;
    rig.actor_mod(enemy, modifier("BlockChance", ModKind::Base, 40.0, &[]))
        .actor_mod(enemy, modifier("Evasion", ModKind::Base, 5000.0, &[]))
        .actor_mod(enemy, flag("CannotBlockAttacks"))
        .actor_mod(enemy, flag("CannotEvade"))
        .hands(AttackHands::MainHand, [1.0, 1.0]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    let main = |stat| rig.hand(Hand::MainHand, stat);
    assert_eq!(main(HandStat::EnemyBlockChance), Some(0.0));
    assert_eq!(main(HandStat::AccuracyHitChance), Some(100.0));
}

#[test]
fn speed_modifiers_round_the_factor_and_the_cooldown_caps_it() {
    // 15% increased and 10% more round to 1.26; a 4 s cooldown allows 0.25 uses per second.
    let mut rig = Rig::new("FireballPlayer", &[], &[]);
    rig.skill_mod(modifier("Speed", ModKind::Inc, 15.0, &[]))
        .skill_mod(modifier("Speed", ModKind::More, 10.0, &[]));
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::Speed), Some(1.05));
    rig.actor_stat(OutStat::Cooldown, 4.0);
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::CastRate), Some(1.05));
    assert_eq!(rig.stat(OutStat::Speed), Some(0.25));
    assert_eq!(rig.stat(OutStat::Time), Some(4.0));
}

#[test]
fn a_skill_with_no_life_to_compare_with_is_a_lua_error() {
    let mut budget = RequestBudget::default();
    let mut state = actors(&mut budget);
    let id = SkillId::new("FireballPlayer").unwrap();
    let skill = state.add_skill(PLAYER, id, &mut budget).unwrap();
    let calc = SkillCalc::new(
        SkillFlags::default(),
        SkillData::default(),
        QueryCfg::table(),
        [None, None],
    );
    state.set_skill_calc(&skill, calc, &mut budget).unwrap();
    let mut rig = Rig {
        state,
        budget,
        skill,
    };
    let err = rig.run(&stage(), None).unwrap_err();
    assert!(
        matches!(err, CalcError::NotANumber { stat: "Life", .. }),
        "{err:?}"
    );
}

fn number(value: f64) -> ModValue {
    ModValue::Number(value)
}

#[test]
fn a_triggered_skill_uses_its_trigger_rate_and_stops_averaging() {
    let data = [
        ("triggered", ModValue::Bool(true)),
        ("triggerRate", number(4.0)),
    ];
    let mut rig = Rig::new("FireballPlayer", &[], &data);
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::TriggerTime), Some(0.25));
    assert_eq!(rig.stat(OutStat::Speed), Some(4.0));
    assert_eq!(rig.stat(OutStat::Time), Some(0.25));
    let calc = rig.state.skill_calc(&rig.skill).unwrap();
    assert_eq!(calc.data.get(SHOW_AVERAGE), Some(&ModValue::Bool(false)));
}

#[test]
fn a_max_hit_rate_becomes_the_hit_time_override() {
    // A 0.3 s override below a 0.5 s hit rate limit is raised to it.
    let data = [
        ("hitTimeOverride", number(0.3)),
        ("maxHitRatePerEnemy", number(0.5)),
    ];
    let mut rig = Rig::new("FireballPlayer", &[], &data);
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::HitTime), Some(0.5));
    assert_eq!(rig.stat(OutStat::HitSpeed), Some(2.0));
    let calc = rig.state.skill_calc(&rig.skill).unwrap();
    assert_eq!(calc.data.number(HIT_TIME_OVERRIDE), Some(0.5));
    assert!(calc.flags.contains("notAverage"));
    assert!(!calc.flags.contains(SHOW_AVERAGE));
}

#[test]
fn a_hit_time_multiplier_waits_for_the_cooldown_after_its_hits() {
    let data = [("hitTimeMultiplier", number(2.0))];
    let mut rig = Rig::new("FireballPlayer", &[], &data);
    rig.actor_stat(OutStat::Cooldown, 10.0);
    rig.skill_mod(flag("CooldownDoesNotLimitSkillSpeed"));
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::HitTime), Some(2.4));
    assert_eq!(rig.stat(OutStat::HitSpeed), Some(1.0 / 12.4));
}

#[test]
fn trauma_adds_the_sustainable_stacks_and_counts_them_as_the_stacks() {
    // One hit per second that always lands, each stack lasting 4 s, sustains 4 stacks.
    let mut rig = Rig::new("BoneshatterPlayer", &ATTACK, &[]);
    let duration = modifier("TraumaDuration", ModKind::Base, 4.0, &[]);
    let ailment = modifier("DamagingAilmentDuration", ModKind::Inc, 100.0, &[]);
    rig.skill_mod(flag("HasTrauma"))
        .skill_mod(duration)
        .skill_mod(ailment)
        .skill_mod(modifier("Accuracy", ModKind::Base, 1000.0, &[]))
        .hands(AttackHands::MainHand, [1.0, 1.0]);
    let id = rig.state.actor_id(PLAYER).unwrap();
    let name = OutputName::from_pob("ActionSpeedMod");
    let world = rig.state.world_mut();
    world.set_stat(id, name, 1.0, &mut rig.budget).unwrap();
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    assert_eq!(
        rig.skill_sum("Multiplier:SustainableTraumaStacks", None),
        4.0
    );
    assert_eq!(rig.skill_sum("Multiplier:TraumaStacks", None), 4.0);
    let combine = CombineSpeed::new(&DATA, RepeatMode::None);
    rig.run(&combine, None).unwrap();
    assert_eq!(rig.stat(OutStat::SustainableTrauma), Some(4.0));
}

#[test]
fn a_crossbow_fires_its_bolts_then_reloads() {
    // 4 bolts at 2 per second, half of them free, reloads always instant.
    let data = [("reloadTime", number(0.8)), ("boltCount", number(4.0))];
    let mut rig = Rig::new("BoneshatterPlayer", &ATTACK, &data);
    let ammo = modifier("ChanceToNotConsumeAmmo", ModKind::Base, 50.0, &[]);
    let instant = modifier("InstantReloadChance", ModKind::Base, 150.0, &[]);
    rig.skill_mod(ammo)
        .skill_mod(instant)
        .hands(AttackHands::MainHand, [2.0, 1.0]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    let main = |stat| rig.hand(Hand::MainHand, stat);
    assert_eq!(main(HandStat::FiringRate), Some(2.0));
    assert_eq!(main(HandStat::EffectiveBoltCount), Some(8.0));
    assert_eq!(main(HandStat::ChanceToReloadInstantly), Some(100.0));
    assert_eq!(main(HandStat::Speed), Some(2.0));
    assert_eq!(main(HandStat::Time), Some(0.5));
    let four = "Multiplier:BoltsReloadedPastFourSeconds";
    assert_eq!(rig.skill_sum(four, None), 4.0);
    assert_eq!(
        rig.skill_sum("Multiplier:BoltsReloadedPastEightSeconds", None),
        8.0
    );
}

fn combine() -> CombineSpeed<'static> {
    CombineSpeed::new(&DATA, RepeatMode::None)
}

#[test]
fn combine_a_averages_the_hands_and_takes_their_harmonic_mean_speed() {
    // pass-dual-wield-maces-warrior-l50: 1.45 and 1.4 combine to 1.4245614035087717.
    let mut rig = Rig::new("BoneshatterPlayer", &DUAL, &[]);
    rig.hands(AttackHands::Both, [1.45, 1.4]);
    for hand in Hand::ALL {
        rig.run(&stage(), Some(hand)).unwrap();
    }
    rig.run(&combine(), None).unwrap();
    let speed = 1.424_561_403_508_771_7;
    assert_eq!(rig.stat(OutStat::Speed), Some(speed));
    assert_eq!(rig.stat(OutStat::Time), Some(1.0 / speed));
    assert_eq!(rig.stat(OutStat::AccuracyHitChance), Some(100.0));
    assert_eq!(rig.stat(OutStat::AccuracyHitChanceUncapped), Some(0.0));
    assert_eq!(rig.stat(OutStat::HitTime), None);
}

#[test]
fn combine_a_of_one_hand_takes_its_values_and_a_slow_attack_sets_one_second_attack_time() {
    let mut rig = Rig::new("BoneshatterPlayer", &ATTACK, &[]);
    rig.hands(AttackHands::MainHand, [0.8, 1.0]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    rig.run(&combine(), None).unwrap();
    assert_eq!(rig.stat(OutStat::Speed), Some(0.8));
    assert_eq!(rig.stat(OutStat::AccuracyHitChanceUncapped), None);
    let condition = VarId::from_pob("OneSecondAttackTime");
    let stage = stage();
    let held = rig.with_ctx(&stage, None, |ctx, _| {
        let actor = Mods::actor(ctx, PLAYER).unwrap();
        let name = [ModName::from_pob("Condition:OneSecondAttackTime")];
        actor.flag(ctx, CfgSel::Nil, &name).unwrap()
    });
    assert!(held, "{condition:?}");
}

#[test]
fn the_off_hand_speed_replaces_the_combined_speed_when_a_mod_says_so() {
    let mut rig = Rig::new("BoneshatterPlayer", &DUAL, &[]);
    rig.skill_mod(flag("UseOffhandAttackSpeed"))
        .hands(AttackHands::Both, [1.45, 1.4]);
    for hand in Hand::ALL {
        rig.run(&stage(), Some(hand)).unwrap();
    }
    rig.run(&combine(), None).unwrap();
    assert_eq!(rig.stat(OutStat::Speed), Some(1.4));
    assert_eq!(
        rig.stat(OutStat::Time),
        rig.hand(Hand::OffHand, HandStat::Time)
    );
}

#[test]
fn combine_a_counts_the_final_repeat_snipe_quantity_and_buffs_on_self() {
    let mut rig = Rig::new("FireballPlayer", &[], &[]);
    let quantity = modifier("QuantityMultiplier", ModKind::Base, 3.0, &[]);
    let stages = modifier("Multiplier:VoltaxicWaitingStages", ModKind::Base, 2.0, &[]);
    rig.actor_stat(OutStat::Repeats, 2.0)
        .skill_mod(flag("TriggeredBySnipe"))
        .skill_mod(quantity)
        .skill_mod(stages);
    rig.run(&CombineSpeed::new(&DATA, RepeatMode::Final), None)
        .unwrap();
    let skill = rig.skill.clone();
    let more = rig.with_ctx(&stage(), None, |ctx, _| {
        let mods = Mods::skill(ctx, &skill).unwrap();
        mods.more(ctx, CfgSel::Nil, &names(["DPS"])).unwrap()
    });
    assert_eq!(more, 0.5);
    let calc = rig.state.skill_calc(&rig.skill).unwrap();
    assert!(calc.flags.contains("channelRelease"));
    assert_eq!(rig.stat(OutStat::QuantityMultiplier), Some(3.0));
    let store = rig.state.mod_db(PLAYER).unwrap();
    let buff = VarId::from_pob("BuffOnSelf");
    let held = rig.state.world().multipliers(store).unwrap();
    let held: Vec<(VarId, f64)> = held.map(|(var, value)| (*var, value)).collect();
    assert!(held.contains(&(buff, 2.0)), "{held:?}");
}

#[test]
fn a_skill_usable_while_moving_slows_movement_by_its_scaled_penalty() {
    // A 50% base penalty, 50% increased, leaves 25% of a 1.2 movement speed.
    let mut rig = Rig::new("FireballPlayer", &[], &[]);
    let mut cfg = QueryCfg::table();
    let moving = skill_type(Tables::new(&DATA), "UsableWhileMoving").unwrap();
    cfg.skill.types.insert(moving);
    let calc = SkillCalc::new(
        SkillFlags::default(),
        SkillData::default(),
        cfg,
        [None, None],
    );
    let (state, budget) = (&mut rig.state, &mut rig.budget);
    state.set_skill_calc(&rig.skill, calc, budget).unwrap();
    let id = state.actor_id(PLAYER).unwrap();
    let name = OutputName::from_pob("MovementSpeedMod");
    state.world_mut().set_stat(id, name, 1.2, budget).unwrap();
    let speed = modifier("SkillMovementSpeed", ModKind::More, -50.0, &[]);
    let penalty = modifier("MovementSpeedPenalty", ModKind::Inc, 50.0, &[]);
    rig.skill_mod(speed).skill_mod(penalty);
    rig.run(&combine(), None).unwrap();
    let movement = rig.stat(OutStat::MovementSpeedWhileUsingSkill);
    assert_eq!(movement, Some(0.25 * 1.2));
    let percent = rig.stat(OutStat::MovementSpeedWhileUsingSkillPercent);
    assert_eq!(percent, Some(25.0));
}

fn main_hand_speed(data: &[(&str, ModValue)], mods: &[Modifier], weapon: WeaponSource) -> f64 {
    let mut rig = Rig::new("BoneshatterPlayer", &ATTACK, data);
    for modifier in mods {
        rig.skill_mod(modifier.clone());
    }
    rig.weapons(AttackHands::MainHand, [weapon, WeaponSource::default()]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    rig.hand(Hand::MainHand, HandStat::Speed).unwrap()
}

fn rate(rate: f64) -> WeaponSource {
    WeaponSource {
        attack_rate: Some(rate),
        ..WeaponSource::default()
    }
}

#[test]
fn a_self_cast_channel_counts_action_speed_before_its_channel_time() {
    let data = [("channelTimeMultiplier", number(3.0))];
    let mut rig = Rig::new("FireballPlayer", &["selfCast"], &data);
    let id = rig.state.actor_id(PLAYER).unwrap();
    let name = OutputName::from_pob("ActionSpeedMod");
    let world = rig.state.world_mut();
    world.set_stat(id, name, 2.0, &mut rig.budget).unwrap();
    rig.run(&stage(), None).unwrap();
    let speed = 1.0 / 1.2 * 2.0;
    assert_eq!(rig.stat(OutStat::ChannelSpeed), Some(speed));
    assert_eq!(rig.stat(OutStat::ChannelTime), Some(3.0 / speed));
    assert_eq!(rig.stat(OutStat::CastRate), Some(speed));
    assert_eq!(rig.stat(OutStat::Speed), Some(speed));
}

#[test]
fn a_totem_channels_before_its_action_speed_and_casts_after_it() {
    let data = [("channelTimeMultiplier", number(3.0))];
    let mut rig = Rig::new("FireballPlayer", &["totem"], &data);
    let totem = modifier("TotemActionSpeed", ModKind::Inc, 50.0, &[]);
    rig.actor_mod(PLAYER, totem);
    rig.run(&stage(), None).unwrap();
    let speed = 1.0 / 1.2;
    assert_eq!(rig.stat(OutStat::ChannelSpeed), Some(speed));
    assert_eq!(rig.stat(OutStat::ChannelTime), Some(3.0 / speed));
    assert_eq!(rig.stat(OutStat::TotemActionSpeed), Some(1.5));
    assert_eq!(rig.stat(OutStat::CastRate), Some(speed * 1.5));
    assert_eq!(rig.stat(OutStat::Speed), Some(speed * 1.5));
}

#[test]
fn an_attack_speed_multiplier_scales_the_weapons_rate() {
    let data = [("attackSpeedMultiplier", number(50.0))];
    let speed = main_hand_speed(&data, &[], rate(1.2));
    assert_eq!(speed, 1.0 / (1.0 / (1.2 * 1.5)));
}

#[test]
fn a_cast_time_that_overrides_attack_time_is_sped_up_by_the_weapon() {
    // Boneshatter's cast time is 1 s; the weapon has 25% increased attack speed.
    let data = [("castTimeOverridesAttackTime", ModValue::Bool(true))];
    let weapon = WeaponSource {
        attack_speed_inc: Some(25.0),
        ..rate(1.2)
    };
    assert_eq!(main_hand_speed(&data, &[], weapon), 1.0 / (1.0 / 1.25));
}

#[test]
fn skill_attack_time_scales_the_base_time_only_when_positive() {
    let added = modifier("Speed", ModKind::Base, 0.5, &[]);
    let doubled = modifier("SkillAttackTime", ModKind::Inc, 100.0, &[]);
    let removed = modifier("SkillAttackTime", ModKind::More, -100.0, &[]);
    let speed = main_hand_speed(&[], &[added.clone(), doubled], rate(1.0));
    assert_eq!(speed, 1.0 / ((1.0 + 0.5) * 2.0));
    let speed = main_hand_speed(&[], &[added, removed], rate(1.0));
    assert_eq!(speed, 1.0 / (1.0 + 0.5));
}

#[test]
fn an_additional_attack_time_is_added_and_sped_up_with_the_final_multiplier() {
    // 50% and 50% final double the rate: 1 / (2 × 2) plus 0.5 / 2.
    let data = [
        ("attackSpeedMultiplier", number(50.0)),
        ("attackSpeedFinal", number(50.0)),
        ("additionalAttackTime", number(0.5)),
    ];
    let mut rig = Rig::new("BoneshatterPlayer", &ATTACK, &data);
    rig.weapons(AttackHands::MainHand, [rate(2.0), WeaponSource::default()]);
    rig.run(&stage(), Some(Hand::MainHand)).unwrap();
    assert_eq!(rig.hand(Hand::MainHand, HandStat::Speed), Some(2.0));
    assert!(rig.mechanics().is_empty());
}

#[test]
fn an_attacks_cast_time_override_is_its_base_time_unscaled_by_the_weapon() {
    let data = [
        ("castTimeOverridesAttackTime", ModValue::Bool(true)),
        ("castTimeOverride", number(0.5)),
    ];
    let weapon = WeaponSource {
        attack_speed_inc: Some(25.0),
        ..rate(1.2)
    };
    assert_eq!(main_hand_speed(&data, &[], weapon), 2.0);
}

fn detonating(limit: Option<f64>) -> Rig {
    let data = [("hitRateLimitedByDetonation", ModValue::Bool(true))];
    let mut rig = Rig::new("FireballPlayer", &[], &data);
    rig.actor_stat(OutStat::DetonationTime, 4.0);
    if let Some(limit) = limit {
        rig.output("ActiveEarthquakeLimit", limit);
    }
    rig
}

#[test]
fn a_detonation_limit_caps_the_hit_rate_and_stops_averaging() {
    // Two patches detonating after 4 s allow a hit every 2 s; Fireball casts every 1.2 s.
    let mut rig = detonating(Some(2.0));
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::HitTime), Some(2.0));
    assert_eq!(rig.stat(OutStat::HitSpeed), Some(0.5));
    let calc = rig.state.skill_calc(&rig.skill).unwrap();
    assert!(calc.flags.contains("notAverage"));
    assert!(rig.mechanics().is_empty());
}

#[test]
fn a_detonation_limit_of_zero_leaves_the_hit_time() {
    let mut rig = detonating(Some(0.0));
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::HitTime), None);
    assert!(rig.mechanics().is_empty());
}

#[test]
fn a_detonation_limit_the_engine_does_not_compute_is_reported() {
    let mut rig = detonating(None);
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::HitTime), None);
    assert_eq!(rig.mechanics(), ["offence.detonation_limit"]);
}

#[test]
fn combine_a_caps_the_combined_attack_time_by_the_detonation_limit() {
    // 1 and 0.25 attacks per second combine to 0.4, a hit every 2.5 s, above 4 s over 2.
    let data = [("hitRateLimitedByDetonation", ModValue::Bool(true))];
    let mut rig = Rig::new("BoneshatterPlayer", &DUAL, &data);
    rig.actor_stat(OutStat::DetonationTime, 4.0)
        .output("ActiveEarthquakeLimit", 2.0)
        .hands(AttackHands::Both, [1.0, 0.25]);
    for hand in Hand::ALL {
        rig.run(&stage(), Some(hand)).unwrap();
    }
    assert_eq!(rig.hand(Hand::MainHand, HandStat::HitTime), Some(2.0));
    assert_eq!(rig.hand(Hand::OffHand, HandStat::HitTime), Some(4.0));
    rig.run(&combine(), None).unwrap();
    assert_eq!(rig.stat(OutStat::HitTime), Some(2.5));
    assert_eq!(rig.stat(OutStat::HitSpeed), Some(0.4));
}

#[test]
fn plague_bearer_releases_at_most_once_per_full_charge() {
    let mut rig = Rig::new("FireballPlayer", &[], &[]);
    rig.output("PlagueBearerStored", 500.0)
        .output("PlagueBearerChargeTime", 4.0);
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::Speed), Some(0.25));
    assert_eq!(rig.stat(OutStat::Time), Some(4.0));
}

#[test]
fn plague_bearer_without_a_source_never_releases() {
    let mut rig = Rig::new("FireballPlayer", &[], &[]);
    rig.output("PlagueBearerStored", 0.0);
    rig.run(&stage(), None).unwrap();
    assert_eq!(rig.stat(OutStat::Speed), Some(0.0));
    assert_eq!(rig.stat(OutStat::Time), Some(0.0));
}

use std::collections::BTreeMap;
use std::num::NonZeroU32;

use tc_core::budget::RequestBudget;
use tc_core::model::{Modifier, TagKind};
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

fn number(value: f64) -> ModValue {
    ModValue::Number(value)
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

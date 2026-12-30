//! Critical hits per pass, `offence.crit` (M3-13; CalcOffence.lua lines 3962-4198).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § crit chance, crit multiplier and
// their combined effect (lines 3961-4197) @ 868135ae

use tc_core::calc::crit::{
    self, ChanceInputs, ChanceScaling, EffectiveRolls, EnemyMultiplier, MultiplierInputs,
    MultiplierScaling, RepeatMode,
};
use tc_core::model::{ModKind, ModName, ModValue};
use tc_data::GameData;

use super::BuffMode;
use super::mods::{Mods, lua_number};
use crate::party::{self, MemberValue};
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, CfgSel, Hand, HandStat, InvocationId, OffenceAt, OutFamily, Stage,
    StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.crit");

/// The mod names the stage reads, interned once.
#[derive(Debug)]
struct Names {
    never_crit: [ModName; 1],
    final_repeat_only: [ModName; 1],
    final_repeat_always: [ModName; 1],
    crit_chance: [ModName; 1],
    parent_main_hand: [ModName; 1],
    party_main_hand: [ModName; 1],
    base_from_main_hand: [ModName; 1],
    base_from_parent: [ModName; 1],
    base_override: [ModName; 1],
    enemy_chance: [ModName; 1],
    cap: [ModName; 1],
    lucky: [ModName; 1],
    bifurcate: [ModName; 1],
    inevitable: [ModName; 1],
    no_multiplier: [ModName; 1],
    multiplier: [ModName; 1],
    enemy_multiplier: [ModName; 1],
    applies_to_degen: [ModName; 1],
}

impl Names {
    fn new() -> Self {
        let name = |pob: &str| [ModName::from_pob(pob)];
        Self {
            never_crit: name("NeverCrit"),
            final_repeat_only: name("SpellSkillsCannotDealCriticalStrikesExceptOnFinalRepeat"),
            final_repeat_always: name("SpellSkillsAlwaysDealCriticalStrikesOnFinalRepeat"),
            crit_chance: name("CritChance"),
            parent_main_hand: name("MainHandCritIsEqualToParent"),
            party_main_hand: name("MainHandCritIsEqualToPartyMember"),
            base_from_main_hand: name("BaseCritFromMainHand"),
            base_from_parent: name("AttackCritIsEqualToParentMainHand"),
            base_override: name("CritChanceBase"),
            enemy_chance: name("SelfCritChance"),
            cap: name("CritChanceCap"),
            lucky: name("CritChanceLucky"),
            bifurcate: name("BifurcateCrit"),
            inevitable: name("InevitableCriticalHits"),
            no_multiplier: name("NoCritMultiplier"),
            multiplier: name("CritMultiplier"),
            enemy_multiplier: name("SelfCritMultiplier"),
            applies_to_degen: name("CritMultiplierAppliesToDegen"),
        }
    }
}

/// The crit stage of one calculation.
#[derive(Debug)]
pub struct Crit {
    mode: BuffMode,
    repeat_mode: RepeatMode,
    per_reroll: f64,
    names: Names,
}

impl Crit {
    /// The stage in `mode` with the config's `repeat_mode`, reading the game data's constants.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data has no inevitable crit penalty.
    pub fn new(
        data: &GameData,
        mode: BuffMode,
        repeat_mode: RepeatMode,
    ) -> Result<Self, CalcError> {
        Ok(Self {
            mode,
            repeat_mode,
            per_reroll: Tables::new(data).scalar("inevitableCritDamageBonusPerReroll")?,
            names: Names::new(),
        })
    }
}

impl Stage for Crit {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::Offence, OutFamily::HandOffence]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let pass = Pass {
            mods: Mods::skill(ctx, &at.skill)?,
            enemy: Mods::actor(ctx, ActorRef::Enemy)?,
            at,
        };
        match self.chance(ctx, &pass)? {
            Some(rolled) => self.multiplier(ctx, &pass, rolled)?,
            None => no_crits(ctx, &pass.at)?,
        }
        pass.set(ctx, HandStat::ScaledDamageEffect, 1.0)
    }
}

/// The stores and pass one invocation reads.
struct Pass {
    mods: Mods,
    enemy: Mods,
    at: OffenceAt,
}

impl Pass {
    fn flag(&self, ctx: &mut StageCtx<'_>, name: &[ModName]) -> Result<bool, CalcError> {
        self.mods.flag(ctx, self.at.cfg(), name)
    }

    fn sum(
        &self,
        ctx: &mut StageCtx<'_>,
        kind: ModKind,
        name: &[ModName],
    ) -> Result<f64, CalcError> {
        self.mods.sum(ctx, kind, self.at.cfg(), name)
    }

    fn set(&self, ctx: &mut StageCtx<'_>, stat: HandStat, value: f64) -> Result<(), CalcError> {
        ctx.set_pass_stat(&self.at, stat, value)
    }
}

/// The crit chance a pass rolled, which its crit multiplier reads.
#[derive(Clone, Copy, Debug)]
struct Rolled {
    chance: f64,
    pre_bifurcate: Option<f64>,
    inevitable: bool,
}

/// Writes the outputs of a pass that cannot crit.
fn no_crits(ctx: &mut StageCtx<'_>, at: &OffenceAt) -> Result<(), CalcError> {
    for (stat, value) in [
        (HandStat::PreEffectiveCritChance, 0.0),
        (HandStat::CritChance, 0.0),
        (HandStat::CritMultiplier, 0.0),
        (HandStat::BonusCritDotMultiplier, 0.0),
        (HandStat::CritEffect, 1.0),
    ] {
        ctx.set_pass_stat(at, stat, value)?;
    }
    Ok(())
}

/// The Lua error PoB raises doing arithmetic on `stat` when it is not a number.
const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}

/// The number PoB does arithmetic on, or the Lua error it raises.
fn number(value: Option<&ModValue>, stat: &'static str) -> Result<f64, CalcError> {
    value.and_then(lua_number).ok_or(not_a_number(stat))
}

impl Crit {
    /// The pass's crit chance, written; `None` when the pass cannot crit.
    fn chance(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<Option<Rolled>, CalcError> {
        if pass.flag(ctx, &self.names.never_crit)? {
            return Ok(None);
        }
        if pass.flag(ctx, &self.names.final_repeat_only)? {
            return self.final_repeat(ctx, pass);
        }
        self.rolled(ctx, pass).map(Some)
    }

    fn final_repeat(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<Option<Rolled>, CalcError> {
        let repeats = ctx.pass_stat(&pass.at, HandStat::Repeats)?.unwrap_or(1.0);
        if repeats.total_cmp(&1.0).is_eq() {
            return Ok(None);
        }
        if !pass.flag(ctx, &self.names.final_repeat_always)? {
            return Err(not_a_number("CritChance"));
        }
        let chance = crit::final_repeat_chance(repeats, self.repeat_mode);
        pass.set(ctx, HandStat::PreEffectiveCritChance, chance)?;
        pass.set(ctx, HandStat::CritChance, chance)?;
        Ok(Some(Rolled {
            chance,
            pre_bifurcate: None,
            inevitable: false,
        }))
    }

    /// The crit chance rolled from the pass's base chance and mods.
    fn rolled(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<Rolled, CalcError> {
        let names = &self.names;
        let own = pass
            .mods
            .override_value(ctx, pass.at.cfg(), &names.crit_chance)?;
        let chance_override = self.linked_override(ctx, pass, own)?;
        let base = self.base(ctx, pass, chance_override.as_ref())?;
        let full =
            matches!(chance_override, Some(ModValue::Number(n)) if n.total_cmp(&100.0).is_eq());
        let scaling = match chance_override {
            Some(_) => ChanceScaling::NONE,
            None => self.chance_scaling(ctx, pass)?,
        };
        // PoB queries the cap and the roll flags while output.CritChance holds the rounded,
        // uncapped chance; no mod tag reads CritChance at 868135ae, so the final value is
        // written once instead.
        let cap = match pass.mods.override_value(ctx, CfgSel::Nil, &names.cap)? {
            Some(cap) => number(Some(&cap), "CritChanceCap")?,
            None => pass.sum(ctx, ModKind::Base, &names.cap)?,
        };
        let effective = if self.mode.is_effective() && !full {
            Some(self.effective_rolls(ctx, pass)?)
        } else {
            None
        };
        let rolled = crit::chance(&ChanceInputs {
            chance_override: full.then_some(100.0),
            base,
            scaling,
            cap,
            effective,
        });
        if let Some(inevitable) = rolled.inevitable {
            let less = NewMod::new("CritMultiplier", ModKind::More, inevitable.less_multiplier);
            ctx.add_skill_mod(&pass.at.skill, less.source("Tree:55135").build())?;
            if let Some(bifurcates) = inevitable.bifurcates {
                pass.set(ctx, HandStat::CritBifurcates, bifurcates)?;
            }
        }
        pass.set(ctx, HandStat::PreEffectiveCritChance, rolled.pre_effective)?;
        pass.set(ctx, HandStat::PreBifurcateCritChance, rolled.pre_bifurcate)?;
        pass.set(ctx, HandStat::CritChance, rolled.chance)?;
        Ok(Rolled {
            chance: rolled.chance,
            pre_bifurcate: Some(rolled.pre_bifurcate),
            inevitable: rolled.inevitable.is_some(),
        })
    }

    /// The crit chance override after the links that copy another actor's main hand.
    fn linked_override(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        own: Option<ModValue>,
    ) -> Result<Option<ModValue>, CalcError> {
        if pass.flag(ctx, &self.names.parent_main_hand)? {
            let parent = parent(pass.at.actor, "MainHandCritIsEqualToParent")?;
            let stats = ctx.state().stats(parent)?;
            return match stats.hand(Hand::MainHand, HandStat::CritChance) {
                Some(chance) => Ok(Some(ModValue::Number(chance))),
                None => main_hand_chance(ctx, parent),
            };
        }
        if pass.flag(ctx, &self.names.party_main_hand)? {
            let chance = match ctx.state().party().member.output("MainHand") {
                None => Some(0.0),
                Some(MemberValue::Table(hand)) => {
                    Some(hand.get("CritChance").copied().unwrap_or(0.0))
                }
                Some(MemberValue::Number(_)) => None,
            };
            return match chance {
                Some(chance) => Ok(Some(ModValue::Number(chance))),
                None => ctx.diagnose(party::UNREADABLE).map(|()| own),
            };
        }
        Ok(own)
    }

    /// The base crit chance: the override, else the pass source's, unless a base override or a
    /// main hand replaces it.
    fn base(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        chance_override: Option<&ModValue>,
    ) -> Result<f64, CalcError> {
        let names = &self.names;
        let from_main_hand = pass.flag(ctx, &names.base_from_main_hand)?;
        let from_parent = pass.flag(ctx, &names.base_from_parent)?;
        let base_override = pass
            .mods
            .override_value(ctx, pass.at.cfg(), &names.base_override)?;
        if let Some(base) = base_override {
            return number(Some(&base), "CritChanceBase");
        }
        if from_main_hand {
            let weapon = main_hand_chance(ctx, pass.at.actor)?;
            return number(weapon.as_ref(), "CritChance");
        }
        if from_parent {
            let parent = parent(pass.at.actor, "AttackCritIsEqualToParentMainHand")?;
            if let Some(chance) = main_hand_chance(ctx, parent)? {
                return number(Some(&chance), "CritChance");
            }
        }
        let source = ctx.pass_source(&pass.at)?.crit_chance();
        match chance_override.or(source) {
            Some(value) => number(Some(value), "CritChance"),
            None => Ok(0.0),
        }
    }

    fn chance_scaling(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<ChanceScaling, CalcError> {
        let names = &self.names;
        let (enemy_added, enemy_increased) = if self.mode.is_effective() {
            let enemy = |ctx: &mut StageCtx<'_>, kind| {
                pass.enemy.sum(ctx, kind, CfgSel::Nil, &names.enemy_chance)
            };
            (enemy(ctx, ModKind::Base)?, enemy(ctx, ModKind::Inc)?)
        } else {
            (0.0, 0.0)
        };
        Ok(ChanceScaling {
            added: pass.sum(ctx, ModKind::Base, &names.crit_chance)?,
            increased: pass.sum(ctx, ModKind::Inc, &names.crit_chance)? + enemy_increased,
            more: pass.mods.more(ctx, pass.at.cfg(), &names.crit_chance)?,
            enemy_added,
        })
    }

    fn effective_rolls(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<EffectiveRolls, CalcError> {
        let names = &self.names;
        let accuracy = ctx.pass_stat(&pass.at, HandStat::AccuracyHitChance)?;
        Ok(EffectiveRolls {
            accuracy_hit_chance: accuracy.ok_or(not_a_number("AccuracyHitChance"))?,
            lucky: pass.flag(ctx, &names.lucky)?,
            bifurcate: pass.flag(ctx, &names.bifurcate)?,
            inevitable: pass
                .flag(ctx, &names.inevitable)?
                .then_some(self.per_reroll),
        })
    }

    /// The pass's crit multiplier and effect, written.
    fn multiplier(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        rolled: Rolled,
    ) -> Result<(), CalcError> {
        let names = &self.names;
        let added = pass.sum(ctx, ModKind::Base, &names.multiplier)?;
        let (scaling, bifurcation, enemy) = if pass.flag(ctx, &names.no_multiplier)? {
            (MultiplierScaling::NoBonus, None, None)
        } else {
            let scaling = self.multiplier_scaling(ctx, pass, added)?;
            let bifurcation = self.bifurcation(ctx, pass, rolled)?;
            (scaling, bifurcation, self.enemy_multiplier(ctx, pass)?)
        };
        let multiplier = crit::multiplier(&MultiplierInputs {
            scaling,
            enemy,
            bifurcation,
            chance: rolled.chance,
        });
        if let Some(pre_effective) = multiplier.pre_effective {
            pass.set(ctx, HandStat::PreEffectiveCritMultiplier, pre_effective)?;
        }
        if let Some(bifurcation) = multiplier.bifurcation {
            pass.set(ctx, HandStat::CritBifurcates, bifurcation.bifurcates)?;
            let more = NewMod::new("CritMultiplier", ModKind::More, bifurcation.more_multiplier);
            let more = more.source("Bifurcated Crit Damage Bonus").build();
            ctx.add_skill_mod(&pass.at.skill, more)?;
        }
        pass.set(ctx, HandStat::CritMultiplier, multiplier.multiplier)?;
        let effect = crit::effect(rolled.chance, multiplier.multiplier);
        pass.set(ctx, HandStat::CritEffect, effect)?;
        let applies = pass.sum(ctx, ModKind::Base, &names.applies_to_degen)?;
        let dot = crit::bonus_dot_multiplier(added, applies);
        pass.set(ctx, HandStat::BonusCritDotMultiplier, dot)
    }

    fn multiplier_scaling(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        added: f64,
    ) -> Result<MultiplierScaling, CalcError> {
        let names = &self.names;
        let increased = pass.sum(ctx, ModKind::Inc, &names.multiplier)?;
        let more = pass.mods.more(ctx, pass.at.cfg(), &names.multiplier)?;
        let skill_cfg = CfgSel::Skill(&pass.at.skill);
        let bonus_override = pass
            .mods
            .override_value(ctx, skill_cfg, &names.multiplier)?
            .map(|bonus| number(Some(&bonus), "CritMultiplier"))
            .transpose()?;
        Ok(MultiplierScaling::Scaled {
            added,
            increased,
            more,
            bonus_override,
        })
    }

    /// The `PreBifurcateCritChance` a crit that bifurcates in effective mode doubles with.
    fn bifurcation(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        rolled: Rolled,
    ) -> Result<Option<f64>, CalcError> {
        if !self.mode.is_effective() || !pass.flag(ctx, &self.names.bifurcate)? || rolled.inevitable
        {
            return Ok(None);
        }
        rolled
            .pre_bifurcate
            .map(Some)
            .ok_or(not_a_number("PreBifurcateCritChance"))
    }

    fn enemy_multiplier(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
    ) -> Result<Option<EnemyMultiplier>, CalcError> {
        if !self.mode.is_effective() {
            return Ok(None);
        }
        let names = &self.names.enemy_multiplier;
        Ok(Some(EnemyMultiplier {
            increased: pass.enemy.sum(ctx, ModKind::Inc, CfgSel::Nil, names)?,
            added: pass.enemy.sum(ctx, ModKind::Base, CfgSel::Nil, names)?,
        }))
    }
}

/// `actor.parent`, or the Lua error of indexing it on an actor without one.
fn parent(actor: ActorRef, flag: &'static str) -> Result<ActorRef, CalcError> {
    match actor {
        ActorRef::Minion => Ok(ActorRef::Player),
        ActorRef::Player | ActorRef::Enemy => Err(not_a_number(flag)),
    }
}

/// `actor.weaponData1.CritChance`, if any.
fn main_hand_chance(ctx: &StageCtx<'_>, actor: ActorRef) -> Result<Option<ModValue>, CalcError> {
    let weapon = ctx.weapon(actor, Hand::MainHand)?;
    Ok(weapon.and_then(|weapon| weapon.crit_chance.clone()))
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use tc_core::budget::RequestBudget;
    use tc_core::model::Modifier;
    use tc_moddb::{Precision, QueryCfg};

    use super::*;
    use crate::party::PartyMembers;
    use crate::test_data::DATA;
    use crate::{
        OutStat, PassKind, SkillCalc, SkillData, SkillFlags, SkillId, State, WeaponSource,
    };

    fn stage(repeat_mode: RepeatMode) -> Crit {
        Crit::new(&DATA, BuffMode::Effective, repeat_mode).unwrap()
    }

    fn flag(name: &str) -> Modifier {
        NewMod::new(name, ModKind::Flag, true).build()
    }

    fn base(name: &str, value: f64) -> Modifier {
        NewMod::new(name, ModKind::Base, value).build()
    }

    /// A spell with `crit` base crit chance, a 100% crit bonus and `mods`, its `Skill` pass at
    /// `pass_stats`, run through `stage`.
    fn run(
        stage: &Crit,
        crit: f64,
        mods: &[Modifier],
        pass_stats: &[(HandStat, f64)],
    ) -> (State, Result<(), CalcError>) {
        run_as(ActorRef::Player, stage, crit, mods, pass_stats, |_| {})
    }

    /// As [`run`], for `actor`'s spell, after `setup` changes the state.
    fn run_as(
        actor: ActorRef,
        stage: &Crit,
        crit: f64,
        mods: &[Modifier],
        pass_stats: &[(HandStat, f64)],
        setup: impl FnOnce(&mut StageCtx<'_>),
    ) -> (State, Result<(), CalcError>) {
        let mut budget = RequestBudget::default();
        let mut state = State::new(Precision::new(2).unwrap());
        for actor in [ActorRef::Player, ActorRef::Enemy, ActorRef::Minion] {
            state.add_actor(actor, &mut budget).unwrap();
        }
        let skill = SkillId::new("Spell").unwrap();
        let skill = state.add_skill(actor, skill, &mut budget).unwrap();
        let mut data = SkillData::default();
        data.set("CritChance", ModValue::Number(crit)).unwrap();
        let calc = SkillCalc::new(SkillFlags::default(), data, QueryCfg::table(), [None, None]);
        state.set_skill_calc(&skill, calc, &mut budget).unwrap();
        let store = state.skill(&skill).unwrap().mod_list();
        let all = [base("CritMultiplier", 100.0), base("CritChanceCap", 100.0)];
        for modifier in all.iter().chain(mods) {
            let world = state.world_mut();
            world.add_mod(store, modifier.clone(), &mut budget).unwrap();
        }
        let invocation = InvocationId {
            stage: ID,
            actor,
            skill: Some(skill),
            hand: None,
            pass: PassKind::Main,
            occurrence: NonZeroU32::MIN,
        };
        let mut ctx = StageCtx::new(&mut state, &mut budget, stage, &invocation);
        let at = OffenceAt::of(&invocation).unwrap();
        setup(&mut ctx);
        for (stat, value) in pass_stats {
            ctx.set_pass_stat(&at, *stat, *value).unwrap();
        }
        let result = stage.run(&mut ctx, &invocation);
        let more = Mods::skill(&ctx, &at.skill)
            .unwrap()
            .more(
                &mut ctx,
                CfgSel::Nil,
                &[ModName::from_pob("CritMultiplier")],
            )
            .unwrap();
        ctx.set_pass_stat(&at, HandStat::DpsMultiplier, more)
            .unwrap();
        (state, result)
    }

    const HITS: [(HandStat, f64); 1] = [(HandStat::AccuracyHitChance, 100.0)];

    fn stat(state: &State, stat: OutStat) -> Option<f64> {
        state.stats(ActorRef::Player).unwrap().get(stat)
    }

    /// The `More` of the skill's `CritMultiplier` mods after the stage.
    fn more_after(state: &State) -> Option<f64> {
        stat(state, OutStat::DpsMultiplier)
    }

    #[test]
    fn never_crit_writes_no_crits_and_skips_the_multiplier() {
        let (state, result) = run(&stage(RepeatMode::Final), 10.0, &[flag("NeverCrit")], &HITS);
        result.unwrap();
        for (out, want) in [
            (OutStat::PreEffectiveCritChance, Some(0.0)),
            (OutStat::CritChance, Some(0.0)),
            (OutStat::CritMultiplier, Some(0.0)),
            (OutStat::BonusCritDotMultiplier, Some(0.0)),
            (OutStat::CritEffect, Some(1.0)),
            (OutStat::ScaledDamageEffect, Some(1.0)),
            (OutStat::PreEffectiveCritMultiplier, None),
            (OutStat::PreBifurcateCritChance, None),
        ] {
            assert_eq!(stat(&state, out), want, "{out:?}");
        }
    }

    #[test]
    fn a_final_repeat_spell_crits_by_repeat_mode_only_when_it_repeats() {
        let mods = [
            flag("SpellSkillsCannotDealCriticalStrikesExceptOnFinalRepeat"),
            flag("SpellSkillsAlwaysDealCriticalStrikesOnFinalRepeat"),
        ];
        let repeats = [HITS[0], (HandStat::Repeats, 4.0)];
        let (state, result) = run(&stage(RepeatMode::Average), 10.0, &mods, &repeats);
        result.unwrap();
        assert_eq!(stat(&state, OutStat::CritChance), Some(25.0));
        assert_eq!(stat(&state, OutStat::PreBifurcateCritChance), None);
        assert_eq!(stat(&state, OutStat::CritEffect), Some(1.25));
        let (state, result) = run(&stage(RepeatMode::Average), 10.0, &mods, &HITS);
        result.unwrap();
        assert_eq!(stat(&state, OutStat::CritChance), Some(0.0));
        assert_eq!(stat(&state, OutStat::CritMultiplier), Some(0.0));
    }

    #[test]
    fn a_final_repeat_spell_that_never_always_crits_is_pobs_lua_error() {
        let mods = [flag(
            "SpellSkillsCannotDealCriticalStrikesExceptOnFinalRepeat",
        )];
        let repeats = [HITS[0], (HandStat::Repeats, 2.0)];
        let (_, result) = run(&stage(RepeatMode::Final), 10.0, &mods, &repeats);
        assert!(matches!(
            result,
            Err(CalcError::NotANumber {
                stat: "CritChance",
                ..
            })
        ));
    }

    #[test]
    fn inevitable_crits_add_their_less_bonus_before_the_multiplier_reads_it() {
        // port-attacks-inevitable-crit-ranger-l50: 10% chance, 100% bonus.
        let mods = [flag("InevitableCriticalHits")];
        let (state, result) = run(&stage(RepeatMode::Final), 10.0, &mods, &HITS);
        result.unwrap();
        assert_eq!(stat(&state, OutStat::CritChance), Some(100.0));
        assert_eq!(stat(&state, OutStat::CritMultiplier), Some(1.15));
        assert_eq!(stat(&state, OutStat::CritEffect), Some(1.15));
        assert_eq!(more_after(&state), Some(0.15));
    }

    #[test]
    fn a_bifurcated_crit_adds_its_more_bonus_after_the_multiplier_reads_it() {
        // port-attacks-garukhan-bifurcated-monk-l50: 50% chance, so 75% after bifurcating.
        let mods = [flag("BifurcateCrit")];
        let (state, result) = run(&stage(RepeatMode::Final), 50.0, &mods, &HITS);
        result.unwrap();
        assert_eq!(stat(&state, OutStat::PreBifurcateCritChance), Some(50.0));
        assert_eq!(stat(&state, OutStat::CritChance), Some(75.0));
        let bifurcates = stat(&state, OutStat::CritBifurcates).unwrap();
        assert_eq!(bifurcates.to_bits(), (1.0_f64 + 25.0 / 75.0).to_bits());
        assert_eq!(stat(&state, OutStat::PreEffectiveCritMultiplier), Some(2.0));
        assert_eq!(stat(&state, OutStat::CritMultiplier), Some(2.33));
        assert_eq!(more_after(&state), Some(1.33));
    }

    #[test]
    fn only_a_numeric_100_override_skips_the_accuracy_roll() {
        let half = [(HandStat::AccuracyHitChance, 50.0)];
        let numeric = NewMod::new("CritChance", ModKind::Override, 100.0).build();
        let (state, result) = run(&stage(RepeatMode::Final), 5.0, &[numeric], &half);
        result.unwrap();
        assert_eq!(stat(&state, OutStat::CritChance), Some(100.0));
        let text = ModValue::Str("100".into());
        let text = NewMod::new("CritChance", ModKind::Override, text).build();
        let (state, result) = run(&stage(RepeatMode::Final), 5.0, &[text], &half);
        result.unwrap();
        assert_eq!(stat(&state, OutStat::PreEffectiveCritChance), Some(100.0));
        assert_eq!(stat(&state, OutStat::CritChance), Some(50.0));
    }

    #[test]
    fn an_effective_roll_without_a_hit_chance_is_pobs_lua_error() {
        let (_, result) = run(&stage(RepeatMode::Final), 5.0, &[], &[]);
        assert!(matches!(
            result,
            Err(CalcError::NotANumber {
                stat: "AccuracyHitChance",
                ..
            })
        ));
    }

    fn party(text: &str) -> PartyMembers {
        let mut party = PartyMembers::default();
        party.member.read(text).unwrap();
        party
    }

    #[test]
    fn a_party_member_crit_link_takes_the_partys_main_hand_crit_else_zero() {
        let mods = [flag("MainHandCritIsEqualToPartyMember")];
        let with = |text: &str| crit_of(ActorRef::Player, &mods, |ctx| ctx.set_party(party(text)));
        assert_eq!(with("MainHand.CritChance=40"), Some(40.0));
        assert_eq!(with("MainHand.Other=1"), Some(0.0));
        assert_eq!(with(""), Some(0.0));
    }

    #[test]
    fn a_party_main_hand_that_is_a_number_is_reported_and_keeps_the_own_chance() {
        let mods = [flag("MainHandCritIsEqualToPartyMember")];
        let setup = |ctx: &mut StageCtx<'_>| ctx.set_party(party("MainHand=5"));
        let (state, result) = run_as(
            ActorRef::Player,
            &stage(RepeatMode::Final),
            7.0,
            &mods,
            &HITS,
            setup,
        );
        result.unwrap();
        let kinds: Vec<_> = state.diagnostics().iter().map(|d| &d.kind).collect();
        assert_eq!(kinds, [&party::UNREADABLE]);
        assert_eq!(stat(&state, OutStat::CritChance), Some(7.0));
    }

    fn weapon(crit: f64) -> WeaponSource {
        WeaponSource {
            crit_chance: Some(ModValue::Number(crit)),
            ..WeaponSource::default()
        }
    }

    /// The `CritChance` of `actor`'s spell with base 5% and `mods`, after `setup`.
    fn crit_of(
        actor: ActorRef,
        mods: &[Modifier],
        setup: impl FnOnce(&mut StageCtx<'_>),
    ) -> Option<f64> {
        let (state, result) = run_as(actor, &stage(RepeatMode::Final), 5.0, mods, &HITS, setup);
        result.unwrap();
        state.stats(actor).unwrap().get(OutStat::CritChance)
    }

    fn set_weapon(ctx: &mut StageCtx<'_>, actor: ActorRef, crit: f64) {
        ctx.set_weapon(actor, Hand::MainHand, weapon(crit)).unwrap();
    }

    #[test]
    fn a_parent_crit_link_takes_the_parents_main_hand_output_then_its_weapon() {
        let mods = [flag("MainHandCritIsEqualToParent")];
        let from_output = crit_of(ActorRef::Minion, &mods, |ctx| {
            set_weapon(ctx, ActorRef::Player, 7.0);
            ctx.set_hand_stat(ActorRef::Player, Hand::MainHand, HandStat::CritChance, 12.0)
                .unwrap();
        });
        assert_eq!(from_output, Some(12.0));
        let from_weapon = crit_of(ActorRef::Minion, &mods, |ctx| {
            set_weapon(ctx, ActorRef::Player, 7.0);
        });
        assert_eq!(from_weapon, Some(7.0));
    }

    #[test]
    fn a_parent_base_crit_link_takes_the_parents_weapon_then_the_source() {
        let mods = [flag("AttackCritIsEqualToParentMainHand")];
        let from_weapon = crit_of(ActorRef::Minion, &mods, |ctx| {
            set_weapon(ctx, ActorRef::Player, 8.0);
        });
        assert_eq!(from_weapon, Some(8.0));
        assert_eq!(crit_of(ActorRef::Minion, &mods, |_| {}), Some(5.0));
    }

    #[test]
    fn base_crit_from_main_hand_takes_the_actors_own_weapon() {
        let mods = [flag("BaseCritFromMainHand")];
        let got = crit_of(ActorRef::Player, &mods, |ctx| {
            set_weapon(ctx, ActorRef::Player, 9.0);
        });
        assert_eq!(got, Some(9.0));
    }

    #[test]
    fn a_base_crit_override_beats_both_weapon_links() {
        let mods = [
            flag("BaseCritFromMainHand"),
            flag("AttackCritIsEqualToParentMainHand"),
            NewMod::new("CritChanceBase", ModKind::Override, 15.0).build(),
        ];
        let got = crit_of(ActorRef::Minion, &mods, |ctx| {
            set_weapon(ctx, ActorRef::Minion, 9.0);
            set_weapon(ctx, ActorRef::Player, 8.0);
        });
        assert_eq!(got, Some(15.0));
    }
}

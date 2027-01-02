//! The pass list and each hand's source, `offence.pass_list` (M3-14; CalcOffence.lua lines 2760-2846).

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § configure damage passes
// (lines 2760-2846); Modules/CalcPerform.lua mergeKeystones (lines 346-357) @ 60e8e7c4

use std::collections::BTreeMap;

use tc_core::calc::damage::DamageType;
use tc_core::model::{ModName, ModValue};
use tc_data::{GameData, NodeKind};

use super::mods::{Mods, lua_number};
use super::{AttackHands, PassList};
use crate::ids::by_hand_mut;
use crate::weapon::HitRange;
use crate::{
    ActorRef, CalcError, CfgSel, Hand, InvocationId, OffenceAt, OutFamily, OutStat, SkillData,
    Stage, StageCtx, StageId, WeaponSource,
};

const ID: StageId = StageId::new("offence.pass_list");
const PRECISE_TECHNIQUE: &str = "Precise Technique";
const ONE_HAND_MACE: &str = "One Hand Mace";
const UNARMED_TYPE: &str = "None";
const CRIT_CHANCE: &str = "CritChance";
const ATTACK_TIME: &str = "attackTime";
const FACEBREAKER: &str = "FacebreakerItemDamage";

/// The `skillData` pairs that set an off hand's damage range of one type.
const OFF_HAND_RANGES: [(DamageType, &str, &str); 3] = [
    (
        DamageType::Physical,
        "setOffHandPhysicalMin",
        "setOffHandPhysicalMax",
    ),
    (DamageType::Fire, "setOffHandFireMin", "setOffHandFireMax"),
    (DamageType::Cold, "setOffHandColdMin", "setOffHandColdMax"),
];

/// The keys of Facebreaker's damage range of one type in a weapon.
const fn facebreaker_keys(kind: DamageType) -> (&'static str, &'static str) {
    match kind {
        DamageType::Physical => ("FacebreakerPhysicalMin", "FacebreakerPhysicalMax"),
        DamageType::Lightning => ("FacebreakerLightningMin", "FacebreakerLightningMax"),
        DamageType::Cold => ("FacebreakerColdMin", "FacebreakerColdMax"),
        DamageType::Fire => ("FacebreakerFireMin", "FacebreakerFireMax"),
        DamageType::Chaos => ("FacebreakerChaosMin", "FacebreakerChaosMax"),
    }
}

/// The pass list and each attacking hand's source, `offence.pass_list`.
#[derive(Debug)]
pub struct ConfigurePasses<'d> {
    data: &'d GameData,
    class: u32,
    precise_technique_in_tree: bool,
    keystone: [ModName; 1],
    crit_override: [ModName; 1],
}

impl<'d> ConfigurePasses<'d> {
    /// The stage reading `data` for a character of class `class` (PoB's `env.classId`).
    #[must_use]
    pub fn new(data: &'d GameData, class: u32) -> Self {
        let precise_technique_in_tree = data
            .nodes()
            .iter()
            .any(|node| node.kind == NodeKind::Keystone && &*node.name == PRECISE_TECHNIQUE);
        Self {
            data,
            class,
            precise_technique_in_tree,
            keystone: [ModName::from_pob("Keystone")],
            crit_override: [ModName::from_pob("WeaponBaseCritChance")],
        }
    }
}

impl Stage for ConfigurePasses<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::HandOffence, OutFamily::OffenceSpeed]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let passes = PassList::from(&ctx.skill_calc(&at.skill)?.flags);
        let PassList::Attack(hands) = passes else {
            return ctx.set_passes(at.actor, &at.skill, passes, [None, None]);
        };
        for &hand in passes.tables() {
            ctx.add_hand(at.actor, hand)?;
        }
        if self.precise_technique(ctx)? {
            ctx.set_flag(at.actor, OutStat::PreciseTechnique, true)?;
        }
        let mods = Mods::skill(ctx, &at.skill)?;
        let skill_cfg = CfgSel::Skill(&at.skill);
        let crit_override = mods.override_value(ctx, skill_cfg, &self.crit_override)?;
        let sources = self.sources(ctx, &at, hands, crit_override.as_ref())?;
        ctx.set_passes(at.actor, &at.skill, passes, sources)
    }
}

impl ConfigurePasses<'_> {
    /// `env.keystonesAdded["Precise Technique"]`: the player's ModDb lists the keystone and the
    /// tree has it.
    fn precise_technique(&self, ctx: &mut StageCtx<'_>) -> Result<bool, CalcError> {
        if !self.precise_technique_in_tree {
            return Ok(false);
        }
        let player = Mods::actor(ctx, ActorRef::Player)?;
        let listed = player.list(ctx, CfgSel::Nil, &self.keystone)?;
        Ok(listed
            .iter()
            .any(|value| matches!(value, ModValue::Str(name) if &**name == PRECISE_TECHNIQUE)))
    }

    fn sources(
        &self,
        ctx: &StageCtx<'_>,
        at: &OffenceAt,
        hands: AttackHands,
        crit_override: Option<&ModValue>,
    ) -> Result<[Option<WeaponSource>; 2], CalcError> {
        let calc = ctx.skill_calc(&at.skill)?;
        let data = &calc.data;
        let mut sources = [None, None];
        for &hand in hands.hands() {
            let mut source = self.source(ctx, at, hand)?;
            if hand == Hand::MainHand && self.facebreaker(ctx, at, &source.extra)? {
                use_facebreaker_damage(&mut source)?;
            }
            let typed = source
                .weapon_type
                .as_deref()
                .is_some_and(|kind| kind != UNARMED_TYPE);
            if let Some(crit) = crit_override
                && typed
            {
                source.crit_chance = Some(crit.clone());
            }
            if let Some(crit) = truthy(data, CRIT_CHANCE) {
                source.crit_chance = Some(crit.clone());
            }
            if hand == Hand::OffHand {
                off_hand_overrides(data, &mut source)?;
            }
            *by_hand_mut(&mut sources, hand) = Some(source);
        }
        Ok(sources)
    }

    /// The hand's source before overrides. A `replaceUnarmed` skill's main hand has only the
    /// rate of its `attackTime` (milliseconds); an `unarmed` skill's hand has the class's weapon.
    fn source(
        &self,
        ctx: &StageCtx<'_>,
        at: &OffenceAt,
        hand: Hand,
    ) -> Result<WeaponSource, CalcError> {
        let calc = ctx.skill_calc(&at.skill)?;
        if hand == Hand::MainHand && calc.flags.contains("replaceUnarmed") {
            let time = calc.data.get(ATTACK_TIME).ok_or(missing(ATTACK_TIME))?;
            return Ok(WeaponSource {
                attack_rate: Some(1000.0 / number(time, ATTACK_TIME)?),
                ..WeaponSource::default()
            });
        }
        let weapon = ctx.weapon(at.actor, hand)?;
        let source = weapon.cloned().ok_or(CalcError::NoPassSource { hand })?;
        if calc.flags.contains("unarmed") {
            self.unarmed()
        } else {
            Ok(source)
        }
    }

    /// `data.unarmedWeaponData[env.classId]`.
    fn unarmed(&self) -> Result<WeaponSource, CalcError> {
        let weapon = self
            .data
            .unarmed_weapon(self.class)
            .ok_or(CalcError::MissingData {
                table: "unarmedWeaponData",
                key: "classId",
            })?;
        Ok(WeaponSource::unarmed(weapon))
    }

    /// Whether the main hand deals Facebreaker's damage: its source says so and the skill can
    /// use a one hand mace.
    fn facebreaker(
        &self,
        ctx: &StageCtx<'_>,
        at: &OffenceAt,
        extra: &BTreeMap<Box<str>, ModValue>,
    ) -> Result<bool, CalcError> {
        if extra
            .get(FACEBREAKER)
            .is_none_or(|value| *value == ModValue::Bool(false))
        {
            return Ok(false);
        }
        let id = ctx.state().skill(&at.skill)?.id();
        let record = self.data.skill(id.as_str()).map_err(CalcError::SkillData)?;
        Ok(record.is_some_and(|skill| {
            skill
                .weapon_types
                .iter()
                .any(|kind| &**kind == ONE_HAND_MACE)
        }))
    }
}

/// Replaces every damage range of `source` with Facebreaker's, 0 where it has none.
fn use_facebreaker_damage(source: &mut WeaponSource) -> Result<(), CalcError> {
    for kind in DamageType::ALL {
        let (min, max) = facebreaker_keys(kind);
        let value = |key: &'static str| match source.extra.get(key) {
            None | Some(ModValue::Bool(false)) => Ok(0.0),
            Some(value) => number(value, key),
        };
        let range = HitRange {
            min: Some(value(min)?),
            max: Some(value(max)?),
        };
        source.damage[kind] = range;
    }
    Ok(())
}

/// The off hand's damage ranges the skill sets, then its attack rate from the skill's attack
/// time.
fn off_hand_overrides(data: &SkillData, source: &mut WeaponSource) -> Result<(), CalcError> {
    for (kind, min, max) in OFF_HAND_RANGES {
        if let (Some(low), Some(high)) = (truthy(data, min), truthy(data, max)) {
            source.damage[kind] = HitRange {
                min: Some(number(low, min)?),
                max: Some(number(high, max)?),
            };
        }
    }
    if let Some(time) = truthy(data, ATTACK_TIME) {
        source.attack_rate = Some(1000.0 / number(time, ATTACK_TIME)?);
    }
    Ok(())
}

/// `skillData[key]` when Lua treats it as true.
fn truthy<'a>(data: &'a SkillData, key: &str) -> Option<&'a ModValue> {
    data.get(key).filter(|_| data.truthy(key))
}

/// `value` as Lua does arithmetic with it.
fn number(value: &ModValue, key: &'static str) -> Result<f64, CalcError> {
    lua_number(value).ok_or(missing(key))
}

const fn missing(key: &'static str) -> CalcError {
    CalcError::NotANumber {
        stage: ID,
        stat: key,
    }
}

#[cfg(test)]
mod tests;

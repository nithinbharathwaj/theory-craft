// Behaviour reference: Modules/CalcOffence.lua calcs.offence § damage disabling flags (lines
// 2576-2581), decay and burning ground (lines 6334-6406), calculate skill DOT components (lines
// 6408-6567) @ 868135ae

use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::pob_math::lua;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, SkillTypeId};
use tc_core::stats::OutStat;
use tc_data::GameData;
use tc_moddb::{QueryCfg, SkillCfg};

use crate::stages::offence::BuffMode;
use crate::stages::offence::mods::{Mods, lua_number};
use crate::stages::offence::resist::EnemyResist;
use crate::stages::offence::speed::{enemy_of, has_type, skill_type};
use crate::stages::setup::tables::Tables;
use crate::{
    CalcError, CfgSel, DiagnosticKind, InvocationId, OffenceAt, OutFamily, SkillData, Stage,
    StageCtx, StageId,
};

const ID: StageId = StageId::new("offence.skill_dot");

/// The mechanic reported for decay and the damage a skill deals while its target has decay.
pub const DECAY: &str = "offence.decay";

/// The mechanic reported for burning ground dropped while moving.
pub const DROPS_BURNING_GROUND: &str = "offence.drops_burning_ground";

/// The mechanic reported for a stacking, ground or Herald of Ash damage over time.
pub const DOT_VARIANT: &str = "offence.skill_dot_variant";

const KEPT_BY_DATA: [(ModFlags, &str); 5] = [
    (ModFlags::AREA, "dotIsArea"),
    (ModFlags::PROJECTILE, "dotIsProjectile"),
    (ModFlags::SPELL, "dotIsSpell"),
    (ModFlags::ATTACK, "dotIsAttack"),
    (ModFlags::HIT, "dotIsHit"),
];

fn names<const N: usize>(pob: [&str; N]) -> [ModName; N] {
    pob.map(ModName::from_pob)
}

#[derive(Debug)]
struct TypeNames {
    base: Box<str>,
    if_decay: Box<str>,
    deal_no: [ModName; 2],
    damage: Box<[ModName]>,
    multiplier: [ModName; 1],
    taken: [ModName; 4],
    dot: OutStat,
    eff_mult: OutStat,
}

impl TypeNames {
    fn new(kind: DamageType) -> Self {
        let mut damage = vec![
            ModName::from_pob("Damage"),
            ModName::from_pob(&format!("{kind}Damage")),
        ];
        if kind.is_elemental() {
            damage.push(ModName::from_pob("ElementalDamage"));
        }
        let (dot, eff_mult) = type_stats(kind);
        Self {
            base: format!("{kind}Dot").into(),
            if_decay: format!("{kind}DotIfDecay").into(),
            deal_no: [
                ModName::from_pob(&format!("DealNo{kind}")),
                ModName::from_pob("DealNoDamage"),
            ],
            damage: damage.into_boxed_slice(),
            multiplier: [ModName::from_pob(&format!("{kind}DotMultiplier"))],
            taken: [
                "DamageTaken".to_owned(),
                "DamageTakenOverTime".to_owned(),
                format!("{kind}DamageTaken"),
                format!("{kind}DamageTakenOverTime"),
            ]
            .map(|pob| ModName::from_pob(&pob)),
            dot,
            eff_mult,
        }
    }
}

const fn type_stats(kind: DamageType) -> (OutStat, OutStat) {
    match kind {
        DamageType::Physical => (OutStat::PhysicalDot, OutStat::PhysicalDotEffMult),
        DamageType::Lightning => (OutStat::LightningDot, OutStat::LightningDotEffMult),
        DamageType::Cold => (OutStat::ColdDot, OutStat::ColdDotEffMult),
        DamageType::Fire => (OutStat::FireDot, OutStat::FireDotEffMult),
        DamageType::Chaos => (OutStat::ChaosDot, OutStat::ChaosDotEffMult),
    }
}

const fn dot_keyword(kind: DamageType) -> KeywordFlags {
    match kind {
        DamageType::Physical => KeywordFlags::PHYSICAL_DOT,
        DamageType::Lightning => KeywordFlags::LIGHTNING_DOT,
        DamageType::Cold => KeywordFlags::COLD_DOT,
        DamageType::Fire => KeywordFlags::FIRE_DOT,
        DamageType::Chaos => KeywordFlags::CHAOS_DOT,
    }
}

#[derive(Debug)]
struct Names {
    types: DamageTypeMap<TypeNames>,
    no_dot: [ModName; 1],
    dot_multiplier: [ModName; 1],
    elemental_taken: [ModName; 1],
    physical_reduction: [ModName; 1],
    aura_effect: [ModName; 1],
    magnitude: [ModName; 1],
    drops_burning_ground: [ModName; 1],
    corrupting_blood: [ModName; 1],
    variants: [ModName; 5],
}

impl Names {
    fn new() -> Self {
        Self {
            types: DamageTypeMap::from_fn(TypeNames::new),
            no_dot: names(["DealNoDamageOverTime"]),
            dot_multiplier: names(["DotMultiplier"]),
            elemental_taken: names(["ElementalDamageTaken"]),
            physical_reduction: names(["PhysicalDamageReduction"]),
            aura_effect: names(["AuraEffect"]),
            magnitude: names(["Magnitude"]),
            drops_burning_ground: names(["DropsBurningGround"]),
            corrupting_blood: names(["dotIsCorruptingBlood"]),
            variants: names([
                "DotCanStack",
                "DotCanStackAsTotems",
                "dotIsBurningGround",
                "dotIsCausticGround",
                "dotIsHeraldOfAsh",
            ]),
        }
    }
}

/// The skill damage over time stage of one calculation.
#[derive(Debug)]
pub struct SkillDot {
    mode: BuffMode,
    cap: f64,
    physical_cap: f64,
    aura: SkillTypeId,
    remote_mined: SkillTypeId,
    resist: EnemyResist,
    names: Names,
}

impl SkillDot {
    /// The stage in `mode`, with the config's enemy resistances, reading the game constants of
    /// `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a constant, a skill type or a resistance
    /// limit.
    pub fn new(
        data: &GameData,
        mode: BuffMode,
        enemy_resists: DamageTypeMap<Option<f64>>,
    ) -> Result<Self, CalcError> {
        let tables = Tables::new(data);
        Ok(Self {
            mode,
            cap: tables.constant("misc", "DotDpsCap")?,
            physical_cap: tables.constant("misc", "EnemyPhysicalDamageReductionCap")?,
            aura: skill_type(tables, "Aura")?,
            remote_mined: skill_type(tables, "RemoteMined")?,
            resist: EnemyResist::new(data, enemy_resists)?,
            names: Names::new(),
        })
    }
}

impl Stage for SkillDot {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[OutFamily::OffenceDot]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let at = OffenceAt::of(invocation)?;
        let mods = Mods::skill(ctx, &at.skill)?;
        let skill_cfg = CfgSel::Skill(&at.skill);
        let can_dot = !mods.flag(ctx, skill_cfg, &self.names.no_dot)?;
        let mut can_deal = DamageTypeMap::from_fn(|_| false);
        for kind in DamageType::ALL {
            can_deal[kind] = !mods.flag(ctx, skill_cfg, &self.names.types[kind].deal_no)?;
        }
        self.report(ctx, &at, mods, can_dot, &can_deal)?;
        let cfgs = DotCfgs::new(ctx, &at)?;
        let mut instance = 0.0;
        for kind in DamageType::ALL {
            let base = if can_deal[kind] {
                self.base(ctx, &at, kind)?
            } else {
                0.0
            };
            if can_dot && base > 0.0 {
                ctx.set_skill_flag(&at.skill, "dot", true)?;
                let total = self.type_dot(ctx, &at, mods, &cfgs, kind, base)?;
                instance = lua::min(instance + total, self.cap);
            }
        }
        ctx.set_stat(at.actor, OutStat::TotalDotInstance, instance)?;
        let total = if mods.flag(ctx, CfgSel::Nil, &self.names.corrupting_blood)? {
            ctx.set_stat(
                at.actor,
                OutStat::CorruptingBloodDPS,
                lua::max(0.0, instance),
            )?;
            0.0
        } else {
            instance
        };
        ctx.set_stat(at.actor, OutStat::TotalDot, total)?;
        ctx.set_stat(at.actor, OutStat::TotalDotCalcSection, instance)
    }
}

impl SkillDot {
    fn report(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        mods: Mods,
        can_dot: bool,
        can_deal: &DamageTypeMap<bool>,
    ) -> Result<(), CalcError> {
        let data = &ctx.skill_calc(&at.skill)?.data;
        let decay = can_dot && can_deal[DamageType::Chaos] && data.truthy("decay");
        let if_decay = DamageType::ALL
            .into_iter()
            .any(|kind| can_deal[kind] && data.truthy(&self.names.types[kind].if_decay));
        if decay || if_decay {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic: DECAY })?;
        }
        let actor = Mods::actor(ctx, at.actor)?;
        let drops = actor.sum(
            ctx,
            ModKind::Base,
            CfgSel::Nil,
            &self.names.drops_burning_ground,
        )?;
        if can_dot && drops > 0.0 && can_deal[DamageType::Fire] {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: DROPS_BURNING_GROUND,
            })?;
        }
        if mods.flag(ctx, CfgSel::Nil, &self.names.variants)? {
            ctx.diagnose(DiagnosticKind::Unsupported {
                mechanic: DOT_VARIANT,
            })?;
        }
        Ok(())
    }

    fn base(&self, ctx: &StageCtx<'_>, at: &OffenceAt, kind: DamageType) -> Result<f64, CalcError> {
        let key = &self.names.types[kind].base;
        data_number(&ctx.skill_calc(&at.skill)?.data, key).ok_or(not_a_number("skill dot"))
    }

    fn type_dot(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        mods: Mods,
        cfgs: &DotCfgs,
        kind: DamageType,
        base: f64,
    ) -> Result<f64, CalcError> {
        let names = &self.names.types[kind];
        let typed = cfgs.typed(kind);
        let effective = if self.mode.is_effective() {
            let effective = self.effective_multiplier(ctx, at, &cfgs.taken, &typed, kind)?;
            ctx.set_stat(at.actor, names.eff_mult, effective)?;
            effective
        } else {
            1.0
        };
        let sel = CfgSel::Given(&typed);
        let increased = mods.sum(ctx, ModKind::Inc, sel, &names.damage)?;
        let more = mods.more(ctx, sel, &names.damage)?;
        let multiplier = match mods.override_value(ctx, sel, &self.names.dot_multiplier)? {
            Some(value) => lua_number(&value).ok_or(not_a_number("DotMultiplier override"))?,
            None => {
                mods.sum(ctx, ModKind::Base, sel, &self.names.dot_multiplier)?
                    + mods.sum(ctx, ModKind::Base, sel, &names.multiplier)?
            }
        };
        let aura = self.aura(ctx, at, mods, sel)?;
        let total = base
            * (1.0 + increased / 100.0)
            * more
            * (1.0 + multiplier / 100.0)
            * aura.unwrap_or(1.0)
            * effective;
        ctx.set_stat(at.actor, names.dot, total)?;
        Ok(total)
    }

    fn effective_multiplier(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        taken_cfg: &QueryCfg,
        typed: &QueryCfg,
        kind: DamageType,
    ) -> Result<f64, CalcError> {
        let enemy = Mods::actor(ctx, enemy_of(ctx, at.actor)?)?;
        let taken = CfgSel::Given(taken_cfg);
        let names = &self.names.types[kind];
        let mut increased = enemy.sum(ctx, ModKind::Inc, taken, &names.taken)?;
        let mut more = enemy.more(ctx, taken, &names.taken)?;
        if kind.is_elemental() {
            let elemental = &self.names.elemental_taken;
            increased += enemy.sum(ctx, ModKind::Inc, taken, elemental)?;
            more *= enemy.more(ctx, taken, elemental)?;
        }
        let resist = if kind == DamageType::Physical {
            let reduction = enemy.sum(
                ctx,
                ModKind::Base,
                CfgSel::Nil,
                &self.names.physical_reduction,
            )?;
            lua::max(0.0, lua::min(reduction, self.physical_cap))
        } else {
            self.resist.resist(ctx, kind, CfgSel::Given(typed))?
        };
        Ok((1.0 - resist / 100.0) * (1.0 + increased / 100.0) * more)
    }

    fn aura(
        &self,
        ctx: &mut StageCtx<'_>,
        at: &OffenceAt,
        mods: Mods,
        typed: CfgSel<'_>,
    ) -> Result<Option<f64>, CalcError> {
        if !has_type(ctx, &at.skill, self.aura)? || has_type(ctx, &at.skill, self.remote_mined)? {
            return Ok(None);
        }
        let effect = mods.modifier(ctx, typed, &self.names.aura_effect)?;
        let magnitude = mods.modifier(ctx, CfgSel::Skill(&at.skill), &self.names.magnitude)?;
        Ok(Some(effect * magnitude))
    }
}

fn data_number(data: &SkillData, key: &str) -> Option<f64> {
    match data.get(key) {
        None | Some(ModValue::Bool(false)) => Some(0.0),
        Some(value) => lua_number(value),
    }
}

struct DotCfgs {
    dot: QueryCfg,
    taken: QueryCfg,
}

impl DotCfgs {
    fn new(ctx: &StageCtx<'_>, at: &OffenceAt) -> Result<Self, CalcError> {
        let calc = ctx.skill_calc(&at.skill)?;
        let skill = calc.cfg();
        let mut dot = QueryCfg::table();
        let mut named = SkillCfg::default();
        named.name.clone_from(&skill.skill.name);
        named.part = skill.skill.part;
        named.types.clone_from(&skill.skill.types);
        named.summon_name.clone_from(&skill.skill.summon_name);
        named.slot_name.clone_from(&skill.skill.slot_name);
        dot.skill = named;
        dot.flags = ModFlags::DOT | skill.flags;
        for (flag, key) in KEPT_BY_DATA {
            if !calc.data.truthy(key) {
                dot.flags.remove(flag);
            }
        }
        let keywords = skill.keyword_flags.unwrap_or(KeywordFlags::empty());
        dot.keyword_flags = Some(keywords.difference(KeywordFlags::HIT));
        let mut taken = dot.clone();
        if calc.data.truthy("dotIsSpell") {
            taken.flags.remove(ModFlags::SPELL);
        }
        Ok(Self { dot, taken })
    }

    fn typed(&self, kind: DamageType) -> QueryCfg {
        let mut typed = self.dot.clone();
        let keywords = typed.keyword_flags.unwrap_or(KeywordFlags::empty());
        typed.keyword_flags = Some(keywords | dot_keyword(kind));
        typed
    }
}

const fn not_a_number(stat: &'static str) -> CalcError {
    CalcError::NotANumber { stage: ID, stat }
}

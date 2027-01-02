//! The prelude of `calcs.offence`: the skill's average flags, armour break, trigger conditions,
//! `SkillData` mods, limits, repeats and the DPS multipliers it adds before the skill type stats.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence (lines 686-1585) @ 60e8e7c4b

use tc_core::budget::{Counter, RequestBudget};
use tc_core::calc::pob_math::lua;
use tc_core::model::{
    KeywordFlags, LuaTable, ModKind, ModName, ModValue, Modifier, TableKey, VarId,
};
use tc_moddb::KindFilter;

use super::{CONVERSION, Run, SKILL_TYPE, lua_number, mod_names, unsupported};
use crate::stages::perform::unmodelled::Reads;
use crate::stages::setup::new_mod::NewMod;
use crate::{ActorRef, CalcError, CfgSel, OutStat, StageCtx};

/// A disabled skill: PoB writes only `CombinedDPS`, which the engine does not model yet.
const DISABLED: &str = "offence.disabled_skill";

/// The flags whose mod conversions and stat bonuses the stage does not calculate, read with a
/// `nil` cfg, in PoB's order.
const CONVERSION_FLAGS: [&str; 30] = [
    "TransfigurationOfBody",
    "TransfigurationOfMind",
    "TransfigurationOfSoul",
    "Battlemage",
    "SkillDamageIncreasedPerRedSupport",
    "SkillSpeedIncreasedPerGreenSupport",
    "SkillCritChanceIncreasedPerBlueSupport",
    "MinionDamageAppliesToPlayer",
    "CompanionDamageAppliesToPlayer",
    "MinionAttackSpeedAppliesToPlayer",
    "SpellDamageAppliesToAttacks",
    "ThornsDamageApplyToAttackDamage",
    "CastSpeedAppliesToAttacks",
    "CastSpeedAppliesToProjectileSpeed",
    "ProjectileSpeedAppliesToBowDamage",
    "WarcryDamageAppliesToSkill",
    "PinBuildupInsteadOfHeavyStunBuildup",
    "FreezeBuildupInsteadOfStunBuildup",
    "ProjectileSpeedAppliesToProjectileDamage",
    "ClawDamageAppliesToUnarmed",
    "ClawAttackSpeedAppliesToUnarmed",
    "ClawCritChanceAppliesToUnarmed",
    "ClawCritChanceAppliesToMinions",
    "ClawCritMultiplierAppliesToMinions",
    "CritChanceIncreasedByUncappedLightningRes",
    "CritChanceIncreasedByLightningRes",
    "CritChanceIncreasedByOvercappedLightningRes",
    "CritChanceIncreasedBySpellSuppressChance",
    "LightRadiusAppliesToAccuracy",
    "CastSpeedAppliesToTrapThrowingSpeed",
];

const FLASK_OUTPUTS: [&str; 5] = [
    "LifeFlaskRecovery",
    "LifeFlask1MaxCharges",
    "LifeFlask2MaxCharges",
    "ManaFlask1MaxCharges",
    "ManaFlask2MaxCharges",
];

/// The skill data whose conversions the stage does not calculate.
const CONVERSION_DATA: [&str; 3] = [
    "arrowSpeedAppliesToAreaOfEffect",
    "gainPercentBaseWandDamageToSpells",
    "gainPercentBaseDaggerDamageToSpells",
];

/// The skill types that cannot repeat.
const NO_REPEAT: [&str; 5] = [
    "Instant",
    "Channel",
    "Triggered",
    "Retaliation",
    "NonRepeatable",
];

/// The gains and conversions to a random element.
const RANDOM: [&str; 4] = [
    "PhysicalDamageGainAsRandom",
    "PhysicalDamageConvertToRandom",
    "PhysicalDamageGainAsColdOrLightning",
    "DamageGainAsRandom",
];

/// Runs the prelude; `false` when the skill is disabled and offence stops.
pub(super) fn run(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<bool, CalcError> {
    let show_average = run.truthy(ctx, "showAverage")?;
    let flag = if show_average {
        "showAverage"
    } else {
        "notAverage"
    };
    run.set_flag(ctx, flag, true)?;
    if run.skill_flag(ctx, "disable")? {
        unsupported(ctx, DISABLED)?;
        return Ok(false);
    }
    let armour_break = run
        .list
        .val(ctx, run.cfg(), &ModName::from_pob("ArmourBreakPerHit"))?;
    run.set(ctx, OutStat::ArmourBreakPerHit, armour_break)?;
    trigger_conditions(run, ctx)?;
    merge_skill_data(run, ctx)?;
    stat_bonuses(run, ctx)?;
    let traps = run.sum(ctx, &["ActiveTrapLimit"])?;
    run.set(ctx, OutStat::ActiveTrapLimit, traps)?;
    let mines = run.sum(ctx, &["ActiveMineLimit"])?;
    run.set(ctx, OutStat::ActiveMineLimit, mines)?;
    flask_reads(run, ctx)?;
    weapon_bonuses(run, ctx)?;
    light_radius(run, ctx)?;
    barrage(run, ctx)?;
    repeats(run, ctx)?;
    late_bonuses(run, ctx)?;
    Ok(true)
}

/// `SkillIsTriggered` and `SkillIsFocused` in the skill cfg, from the skill data, and the
/// matching flags.
fn trigger_conditions(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    for (var, key, flag) in [
        ("SkillIsTriggered", "triggered", "triggered"),
        ("SkillIsFocused", "chanceToTriggerOnFocus", "focused"),
    ] {
        let var = VarId::from_pob(var);
        let set = run.truthy(ctx, key)?;
        let held =
            (ctx.skill_calc(&run.at.skill)?.cfg().skill_conditions()).any(|(at, _)| *at == var);
        if set || held {
            ctx.set_cfg_condition(&run.at.skill, None, var, set)?;
        }
        if set {
            run.set_flag(ctx, flag, true)?;
        }
    }
    Ok(())
}

/// Applies the skill's `SkillData` mods in order: each sets its key, or with `merge = "MAX"`
/// keeps the larger of its value and the key's.
fn merge_skill_data(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let values = run.list.list(ctx, run.cfg(), &mod_names(&["SkillData"]))?;
    ctx.charge_iter(values.len())?;
    for value in values {
        let ModValue::Table(table) = value else {
            unsupported(ctx, CONVERSION)?;
            continue;
        };
        let (Some(ModValue::Str(key)), Some(value)) =
            (field(&table, "key"), field(&table, "value"))
        else {
            unsupported(ctx, CONVERSION)?;
            continue;
        };
        let value = match (field(&table, "merge"), value) {
            (Some(ModValue::Str(merge)), ModValue::Number(number)) if &**merge == "MAX" => {
                let held = run.data(ctx, key)?.unwrap_or(0.0);
                ModValue::Number(lua::max(*number, held))
            }
            (_, value) => value.clone(),
        };
        ctx.set_skill_data(&run.at.skill, key, value)?;
    }
    Ok(())
}

fn field<'t>(table: &'t LuaTable, key: &str) -> Option<&'t ModValue> {
    table.get(&TableKey::Str(key.into()))
}

/// The stat bonuses and mod conversions between the skill data and the limits, none of which
/// the stage calculates: each one present is reported.
fn stat_bonuses(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let actor = super::Mods::actor(ctx, run.actor())?;
    let elusive = actor.flag(ctx, CfgSel::Nil, &mod_names(&["Elusive"]))?;
    if elusive && run.flag_nil(ctx, "SupportedByNightblade")? {
        unsupported(ctx, CONVERSION)?;
    }
    let conditions = ctx
        .state()
        .world()
        .conditions(ctx.state().mod_db(run.actor())?);
    let energy_blade = VarId::from_pob("AffectedByEnergyBlade");
    let blade = conditions.map_err(|source| CalcError::ModDb {
        stage: None,
        source,
    })?;
    if blade
        .into_iter()
        .any(|(var, set)| *var == energy_blade && set)
    {
        unsupported(ctx, "skills.energy_blade")?;
    }
    Ok(())
}

fn flask_reads(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let output = |name: &str| FLASK_OUTPUTS.contains(&name);
    let never = |_: &str| false;
    let reads = Reads {
        condition: &never,
        multiplier: &never,
        output: &output,
    };
    let mut store = Some(ctx.state().skill(&run.at.skill)?.mod_list());
    let found = ctx.query(|world, budget| {
        while let Some(at) = store {
            let read = match world.list_mods(at) {
                Ok(mods) => any_reads(mods.iter(), &reads, budget)?,
                Err(_) => {
                    let mods = world.buckets(at)?.flat_map(|(_, bucket)| bucket);
                    any_reads(mods, &reads, budget)?
                }
            };
            if read {
                return Ok(true);
            }
            store = world.parent_of(at)?;
        }
        Ok(false)
    })?;
    if found {
        unsupported(ctx, CONVERSION)?;
    }
    Ok(())
}

fn any_reads<'m>(
    mods: impl Iterator<Item = &'m Modifier>,
    reads: &Reads<'_>,
    budget: &mut RequestBudget,
) -> Result<bool, tc_moddb::Error> {
    for modifier in mods {
        budget.charge_iter(Counter::ModEvals, 1)?;
        if reads.modifier(modifier) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The weapon and flag conversions from Battlemage to the light radius, reported when present.
fn weapon_bonuses(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let spellblade = mod_names(&["OneHandWeaponDamageAppliesToSpells"]);
    let mut found = run.list.max(ctx, run.cfg(), &spellblade)?.is_some()
        || run.flag(ctx, "MinionDamageAppliesToPlayer")?;
    if run.actor() == ActorRef::Minion {
        let actor = super::Mods::actor(ctx, run.actor())?;
        found |= actor.flag(ctx, CfgSel::Nil, &mod_names(&["GainMainHandDmgFromParent"]))?;
    }
    for name in CONVERSION_FLAGS
        .into_iter()
        .chain(["LightRadiusAppliesToDamage"])
    {
        found |= run.flag_nil(ctx, name)?;
    }
    for key in CONVERSION_DATA {
        found |= run.truthy(ctx, key)?;
    }
    if found {
        unsupported(ctx, CONVERSION)?;
    }
    Ok(())
}

/// The light radius increases that also apply to the skill: each `LightRadius` INC mod adds an
/// `AreaOfEffect` INC mod at the skill's percentage, floored, and an ignite `AilmentMagnitude`
/// INC mod at its raw value, as PoB copies `mod.value`; both keep its source, flags and tags.
fn light_radius(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let area = run.sum(ctx, &["LightRadiusAppliesToAreaOfEffect"])?;
    let ignite = run.flag(ctx, "LightRadiusAppliesToIgniteMagnitude")?;
    if area == 0.0 && !ignite {
        return Ok(());
    }
    let names = mod_names(&["LightRadius"]);
    let kinds = KindFilter::Only(ModKind::Inc);
    let increases = ctx.query_skill(&run.at.skill, run.cfg(), |world, store, cfg, budget| {
        let rows = world.tabulate(store, kinds, cfg, &names, budget)?;
        Ok(rows
            .into_iter()
            .map(|row| row.modifier.clone())
            .collect::<Vec<_>>())
    })?;
    ctx.charge_iter(increases.len())?;
    for increase in &increases {
        let Some(value) = lua_number(&increase.value) else {
            unsupported(ctx, CONVERSION)?;
            continue;
        };
        if area != 0.0 {
            let value = lua::floor(value * area / 100.0);
            let keywords = increase.keyword_flags;
            run.add(ctx, applied(increase, "AreaOfEffect", value, keywords))?;
        }
        if ignite {
            let keywords = increase.keyword_flags | KeywordFlags::IGNITE;
            run.add(ctx, applied(increase, "AilmentMagnitude", value, keywords))?;
        }
    }
    Ok(())
}

/// An INC mod `name` of `value` with `keywords`, and the flags, source and tags of `from`.
fn applied(from: &Modifier, name: &str, value: f64, keywords: KeywordFlags) -> Modifier {
    let mut to = NewMod::new(name, ModKind::Inc, value)
        .flags(from.flags)
        .keyword_flags(keywords)
        .build();
    to.source.clone_from(&from.source);
    to.tags.clone_from(&from.tags);
    to
}

/// Sequential projectiles of a barrageable skill: a DPS multiplier per repeat, or per
/// additional projectile with the attack time it adds.
fn barrage(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if !(run.has_type(ctx, "Barrageable")? && run.flag_nil(ctx, "SequentialProjectiles")?) {
        return Ok(());
    }
    for name in ["OneShotProj", "NoAdditionalProjectiles", "TriggeredBySnipe"] {
        if run.flag_nil(ctx, name)? {
            return Ok(());
        }
    }
    let repeats = run.sum(ctx, &["BarrageRepeats"])?;
    if repeats > 0.0 {
        let multiplier = repeats * run.modifier(ctx, &["BarrageRepeatDamage"])? * 100.0;
        let dps = NewMod::new("DPS", ModKind::More, multiplier).source("Barrage Repeats");
        return run.add(ctx, dps.build());
    }
    let (base, more) = run.projectiles(ctx)?;
    let additional = (base - 1.0) * more;
    if additional <= 0.0 {
        return Ok(());
    }
    let mut penalty = run.sum(ctx, &["BarrageAttackTimePenalty"])?;
    if penalty == 0.0 {
        penalty = 100.0;
    }
    let name = ctx.skill_calc(&run.at.skill)?.cfg().skill.name.clone();
    let source = format!(
        "{}: {}% attack time per add. projectile",
        name.as_deref().unwrap_or_default(),
        lua::format(lua::Conversion::Decimal, penalty)
    );
    let time = NewMod::new("SkillAttackTime", ModKind::More, penalty * additional).source(&source);
    ctx.replace_skill_mod(&run.at.skill, time.build())?;
    let dps = NewMod::new("DPS", ModKind::More, base).source("Barrage Repeats");
    run.add(ctx, dps.build())
}

/// `Repeats`, and `RepeatCount` when the skill repeats; the repeat bonuses depend on the
/// repeat mode configuration and are reported.
fn repeats(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    let mut can_repeat = !run.flag_nil(ctx, "CannotRepeat")?
        && (run.has_type(ctx, "Attack")? || run.has_type(ctx, "Spell")?);
    for name in NO_REPEAT {
        can_repeat &= !run.has_type(ctx, name)?;
    }
    let count = if can_repeat {
        run.sum(ctx, &["RepeatCount"])?
    } else {
        0.0
    };
    let repeats = 1.0 + count;
    run.set(ctx, OutStat::Repeats, repeats)?;
    if repeats > 1.0 {
        run.set(ctx, OutStat::RepeatCount, repeats)?;
        unsupported(ctx, CONVERSION)?;
    }
    Ok(())
}

/// The prelude after the repeats: crossbow ammunition, grenades, the dual-wield DPS multiplier,
/// seals, random elements and momentum.
fn late_bonuses(run: &Run<'_>, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
    if run.has_type(ctx, "CrossbowSkill")?
        && !(run.has_type(ctx, "Grenade")? || run.has_type(ctx, "CrossbowAmmoSkill")?)
    {
        unsupported(ctx, SKILL_TYPE)?;
    }
    if run.has_type(ctx, "Grenade")? {
        let twice = lua::min(run.sum(ctx, &["GrenadeActivateTwice"])?, 100.0);
        let dps = NewMod::new("DPS", ModKind::More, twice).source("Grenade Activate Twice");
        ctx.add_mod(run.actor(), dps.build())?;
    }
    if run.skill_flag(ctx, "bothWeaponAttack")? && run.truthy(ctx, "doubleHitsWhenDualWielding")? {
        let dps = NewMod::new("DPS", ModKind::More, 100.0).source("Hits with both weapons");
        run.add(ctx, dps.build())?;
    }
    if run.flag_nil(ctx, "HasSeals")? && !run.flag_nil(ctx, "NoRepeatBonuses")? {
        unsupported(ctx, CONVERSION)?;
    }
    if run.sum(ctx, &RANDOM)? > 0.0 {
        run.set_flag(ctx, "randomPhys", true)?;
        unsupported(ctx, CONVERSION)?;
    }
    if run.flag_nil(ctx, "SupportedByMomentum")? {
        unsupported(ctx, CONVERSION)?;
    }
    Ok(())
}

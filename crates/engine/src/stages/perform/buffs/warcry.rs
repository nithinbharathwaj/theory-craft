//! A warcry's empowers and its buff on the player, scaled by its uptime (design note 0034 §2).

// Behaviour reference: src/Modules/CalcPerform.lua calcs.perform § Infernal Cry's extra fire
// damage (lines 1620-1625), § buffs, Warcry (lines 2415-2502); src/Modules/CalcOffence.lua
// calcSkillCooldown (lines 414-438), calcSkillDuration (lines 451-463) @ 868135ae

use tc_core::calc::pob_math::lua;
use tc_core::calc::skill_time::{CooldownInputs, Duration, StoredUses};
use tc_core::model::{ModKind, Modifier, TagKind, VarId};
use tc_moddb::Rounding;

use super::{BUFF_EFFECT, BUFF_MORE, Gathered, LoopSkill, On, Player, mod_names, scaled};
use crate::stages::setup::new_mod::NewMod;
use crate::stages::setup::tables::Tables;
use crate::{ActorRef, CalcError, SkillBuff, SkillRef, StageCtx};

/// The warcry buff `buff` of `skill`, with the main skill `main`: its empowers and, unless the
/// warcry cannot share its buffs or the player cannot gain them, its mods on the player.
pub(super) fn warcry(
    ctx: &mut StageCtx<'_>,
    (player, main): (&Player, Option<&SkillRef>),
    (skill, buff): (&LoopSkill, &SkillBuff),
    tables: Tables<'_>,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let power = warcry_power(ctx, player.on())?;
    let nil = On {
        store: skill.store,
        cfg: &player.nil,
    };
    let cap = nil.sum_base(ctx, "WarcryPowerCap")?;
    let per = nil.sum_base(ctx, "WarcryPowerPer")?;
    let name = warcry_name(&buff.name);
    let main_cfg = match main {
        Some(main) => ctx.state().skill_calc(main)?.cfg().clone(),
        None => player.nil.clone(),
    };
    let with_main = On {
        store: skill.store,
        cfg: &main_cfg,
    };
    let empowered = with_main.sum_base(ctx, &format!("{name}EmpoweredAttacks"))?;
    let base = empowered + lua::floor(lua::min(power, cap) / per);
    if base > 0.0 {
        let extra = nil.sum_base(ctx, "ExtraEmpoweredAttacks")?;
        let more = nil.more(ctx, &["ExtraEmpoweredAttacks"])?;
        let empowers = NewMod::new(
            &format!("Num{name}Empowers"),
            ModKind::Base,
            (base + extra) * more,
        );
        ctx.add_mod(ActorRef::Player, empowers.build())?;
        if !gathered.warcries.contains(&buff.name) {
            let count = NewMod::new("Multiplier:EmpoweringWarcryCount", ModKind::Base, 1.0);
            ctx.add_mod(ActorRef::Player, count.source(&buff.name).build())?;
            gathered.warcries.push(buff.name.clone());
        }
    }
    if nil.flag(ctx, &["CannotShareWarcryBuffs"])? {
        return Ok(());
    }
    if buff.mods.iter().any(raw_effect) {
        gathered.unsupported("perform.warcry_buffs");
    }
    let uptime = if player.on().flag(ctx, &["Condition:WarcryMaxHit"])? {
        1.0
    } else {
        let tick = tables.constant("misc", "ServerTickRate")?;
        let duration = duration(ctx, skill, player, tables)?;
        lua::min(duration / cooldown(ctx, skill, tick)?, 1.0)
    };
    if player.on().flag(ctx, &["CannotGainWarcryBuffs"])? || buff.tag.apply_not_player {
        return Ok(());
    }
    ctx.set_condition(
        ActorRef::Player,
        VarId::from_pob(&format!("AffectedBy{name}")),
        true,
    )?;
    let on = skill.on();
    let inc = on.sum(ctx, &BUFF_EFFECT)?;
    let more = on.more(ctx, &BUFF_MORE)? * on.magnitude(ctx)?;
    gathered.read_scale_of(skill);
    let scale = (1.0 + inc / 100.0) * more * uptime;
    let src = scaled(ctx, &buff.mods, scale, Rounding::Truncate)?;
    gathered.buffs.merge(&buff.name, src);
    Ok(())
}

/// `InfernalExtraFireDamage` on the player from the first Infernal Cry among the player's
/// warcries, with the main skill's cfg.
pub(super) fn infernal_fire(ctx: &mut StageCtx<'_>, player: &Player) -> Result<(), CalcError> {
    let warcries: Vec<SkillRef> = ctx
        .state()
        .effects()
        .iter()
        .filter(|effect| effect.skill.flags.contains("warcry"))
        .map(|effect| effect.skill.mod_list.clone())
        .collect();
    ctx.charge_iter(warcries.len())?;
    for skill in &warcries {
        let name = &ctx.state().skill_calc(skill)?.cfg().skill.name;
        if name.as_deref() != Some("Infernal Cry") || player.on().flag(ctx, &["InfernalActive"])? {
            continue;
        }
        let main_cfg = match &player.main {
            Some(main) => ctx.state().skill_calc(main)?.cfg().clone(),
            None => player.nil.clone(),
        };
        let with_main = On {
            store: ctx.state().skill(skill)?.mod_list(),
            cfg: &main_cfg,
        };
        let gain = with_main.sum_base(ctx, "InfernalExtraFireDamageMultiplier")?;
        let fire = NewMod::new("InfernalExtraFireDamage", ModKind::Base, gain);
        ctx.add_mod(ActorRef::Player, fire.build())?;
        let active = NewMod::new("InfernalActive", ModKind::Flag, true);
        ctx.add_mod(ActorRef::Player, active.build())?;
    }
    Ok(())
}

/// The warcry power the buff loop reads: its override, else its `BASE` times its increase, at
/// least `MinimumWarcryPower`.
fn warcry_power(ctx: &mut StageCtx<'_>, player: On<'_>) -> Result<f64, CalcError> {
    let names = mod_names(&["WarcryPower"]);
    let overridden = ctx.query(|world, budget| {
        let value = world.override_value(player.store, player.cfg, &names, budget)?;
        Ok(value.map(std::borrow::Cow::into_owned))
    })?;
    if let Some(value) = overridden {
        return crate::stages::offence::mods::lua_number(&value).ok_or(CalcError::NotANumber {
            stage: super::ID,
            stat: "WarcryPower",
        });
    }
    let base = player.sum_base(ctx, "WarcryPower")?;
    let increased = player.sum(ctx, &["WarcryPower"])?;
    let minimum = player.sum_base(ctx, "MinimumWarcryPower")?;
    Ok(lua::max(base * (1.0 + increased / 100.0), minimum))
}

/// `buff.name:gsub(" Cry", ""):gsub("'s", ""):gsub(" ", "")`.
fn warcry_name(name: &str) -> String {
    name.replace(" Cry", "").replace("'s", "").replace(' ', "")
}

/// Whether a mod's first tag is a `GlobalEffect` the engine keeps raw, such as one with a
/// warcry power `div`.
fn raw_effect(modifier: &Modifier) -> bool {
    modifier
        .tags
        .first()
        .is_some_and(|tag| matches!(tag.kind, TagKind::Unknown(_)) && tag.is_global_effect())
}

/// `calcSkillDuration` of the warcry: its primary duration before rounding.
fn duration(
    ctx: &mut StageCtx<'_>,
    skill: &LoopSkill,
    player: &Player,
    tables: Tables<'_>,
) -> Result<f64, CalcError> {
    let on = skill.on();
    let data = &ctx.state().skill_calc(&skill.skill)?.data;
    let (own, debuff) = (data.number("duration"), data.truthy("debuff"));
    let mut names = vec!["Duration", "PrimaryDuration", "DamagingAilmentDuration"];
    if data.truthy("mineDurationAppliesToSkill") {
        names.push("MineDuration");
    }
    let modifier = on.plain(ctx, &names)?;
    let base = own.unwrap_or(0.0) + on.sum_base_names(ctx, &["Duration", "PrimaryDuration"])?;
    let debuff = match (debuff, player.mode.is_effective()) {
        (false, _) => None,
        (true, false) => Some(1.0),
        (true, true) => {
            let enemy = On {
                store: player.enemy,
                cfg: &skill.cfg,
            };
            let expire = enemy.plain(ctx, &["BuffExpireFaster"])?;
            let cap = tables.constant("misc", "BuffExpirationSlowCap")?;
            Some(1.0 / lua::max(cap, expire))
        }
    };
    Ok(Duration {
        base,
        modifier,
        debuff,
    }
    .seconds())
}

/// `calcSkillCooldown` of the warcry: its cooldown, rounded up to the tick unless it stores
/// several uses.
fn cooldown(ctx: &mut StageCtx<'_>, skill: &LoopSkill, tick: f64) -> Result<f64, CalcError> {
    let on = skill.on();
    let data = &ctx.state().skill_calc(&skill.skill)?.data;
    let own = data.number("cooldown");
    let several = data.number("storedUses").is_some_and(|uses| uses > 1.0)
        || data.number("VaalStoredUses").is_some_and(|uses| uses > 1.0);
    let names = mod_names(&["CooldownRecovery"]);
    let overridden = ctx.query(|world, budget| {
        let value = world.override_value(on.store, on.cfg, &names, budget)?;
        Ok(value.map(std::borrow::Cow::into_owned))
    })?;
    let several = several || on.sum_base(ctx, "AdditionalCooldownUses")? > 0.0;
    let inputs = CooldownInputs {
        own,
        added: on.sum_base(ctx, "CooldownRecovery")?,
        temporalis: on.sum_base(ctx, "CooldownRecoveryFromTemporalis")?,
        overridden: overridden
            .as_ref()
            .and_then(crate::stages::offence::mods::lua_number),
        recovery: on.plain(ctx, &["CooldownRecovery"])?,
        stored_uses: if several {
            StoredUses::Several
        } else {
            StoredUses::Single
        },
    };
    Ok(inputs.cooldown(tick).seconds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warcry_names_drop_cry_possessives_and_spaces() {
        assert_eq!(warcry_name("Infernal Cry"), "Infernal");
        assert_eq!(warcry_name("Seismic Cry"), "Seismic");
        assert_eq!(warcry_name("Ancestral Cry"), "Ancestral");
        assert_eq!(warcry_name("General's Cry"), "General");
        assert_eq!(warcry_name("Battle Rage Cry"), "BattleRage");
    }
}

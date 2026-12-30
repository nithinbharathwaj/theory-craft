// Behaviour reference: CalcPerform.lua calcs.perform § the skill buff loop: an aura's extra
// debuff (lines 2602-2637), Debuff and AuraDebuff (lines 2640-2708), Curse and CurseBuff
// (lines 2709-2757); § curse limits and slots (lines 3247-3337); § debuffs and curses applied
// (lines 3380-3405) @ 868135ae

mod slots;

use tc_core::calc::pob_math::lua;
use tc_core::calc::scaler::Scaler;
use tc_core::model::{Amount, EffectType, ModKind, Modifier, VarId};
use tc_moddb::Rounding;

use self::slots::{Limits, Slots};
use super::{Gathered, LoopSkill, On, Player, affected_by, compact, extra_mods, scaled};
use crate::party;
use crate::stages::setup::new_mod::NewMod;
use crate::{ActorRef, CalcError, SkillBuff, StageCtx};

pub(super) const READS: [&str; 13] = [
    "CurseEffect",
    "DebuffEffect",
    "AuraEffect",
    "BuffEffect",
    "BuffEffectOnSelf",
    "Magnitude",
    "ExtraAuraDebuffEffect",
    "CurseEffectOnSelf",
    "Hexproof",
    "CursesIgnoreHexproof",
    "CursesIgnoreCurseLimit",
    "SocketedCursesAdditionalLimit",
    "SelfAurasOnlyAffectYou",
];

pub(super) const LIMIT_READS: [&str; 4] = [
    "EnemyCurseLimit",
    "EnemyMarkLimit",
    "SocketedCursesHexLimitValue",
    "CurseLimitIsMaximumPowerCharges",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Curse {
    pub(super) name: Box<str>,
    pub(super) mark: bool,
    pub(super) ally: bool,
    pub(super) ignores_limit: bool,
    pub(super) socketed_limit: bool,
    pub(super) enemy_mods: Vec<Modifier>,
    pub(super) player_mods: Vec<Modifier>,
}

#[derive(Clone, Copy)]
pub(super) struct CurseTypes {
    pub(super) mark: bool,
    pub(super) aura: bool,
    pub(super) triggered: bool,
}

pub(super) fn debuff(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    skill: &LoopSkill,
    buff: &SkillBuff,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let stacks = stack_count(ctx, skill, buff)?;
    if !player.mode.is_effective() || stacks <= 0.0 {
        return Ok(());
    }
    for actor in [ActorRef::Enemy, ActorRef::Player] {
        ctx.set_condition(actor, affected_by(&buff.name), true)?;
    }
    let (mult, extra) = if buff.effect_type == EffectType::AuraDebuff {
        let extra = extra_mods(ctx, player.with(skill), "ExtraAuraDebuffEffect")?;
        let mult = if player.on().flag(ctx, &["SelfAurasOnlyAffectYou"])? {
            0.0
        } else {
            skill.on().effect(ctx, &AURA_DEBUFF, &AURA_DEBUFF)?
        };
        (mult, extra)
    } else {
        let own = format!("{}Magnitude", compact(&buff.name));
        let specific = skill.on().plain(ctx, &[&own])?;
        let magnitude = skill.on().magnitude(ctx)?;
        let inc = skill.on().sum(ctx, &["DebuffEffect"])?;
        let more = skill.on().more(ctx, &["DebuffEffect"])? * magnitude * specific;
        gathered.read_name(own);
        (Scaler::new(inc, more).factor(), Vec::new())
    };
    let scale = mult * stacks;
    let mut src = scaled(ctx, &buff.mods, scale, Rounding::Truncate)?;
    src.extend(scaled(ctx, &extra, scale, Rounding::Truncate)?);
    if skill.data.stack_count.is_some() || buff.tag.stack.is_some() {
        let name = format!("Multiplier:{}Stack", buff.name);
        let stack = NewMod::new(&name, ModKind::Base, stacks).source(&buff.name);
        src.push(stack.build());
    }
    gathered.read_scale_of(skill);
    gathered.debuffs.merge(&buff.name, src);
    Ok(())
}

const AURA_DEBUFF: [&str; 3] = ["AuraEffect", "BuffEffect", "DebuffEffect"];

fn stack_count(
    ctx: &mut StageCtx<'_>,
    skill: &LoopSkill,
    buff: &SkillBuff,
) -> Result<f64, CalcError> {
    let Some(stack) = &buff.tag.stack else {
        return Ok(skill.data.stack_count.unwrap_or(1.0));
    };
    let multiplier = |var: &VarId| format!("Multiplier:{}", var.pob_name());
    let count = skill.on().sum_base(ctx, &multiplier(&stack.var))?;
    Ok(match &stack.limit {
        None => count,
        Some(Amount::Value(limit)) => lua::min(count, limit.value()),
        Some(Amount::Var(var)) => lua::min(count, skill.on().sum_base(ctx, &multiplier(var))?),
    })
}

pub(super) fn aura_extra_debuff(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    skill: &LoopSkill,
    buff: &SkillBuff,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    if !player.mode.is_effective() {
        return Ok(());
    }
    let extra = extra_mods(ctx, player.with(skill), "ExtraAuraDebuffEffect")?;
    if extra.is_empty()
        || player.on().flag(ctx, &["SelfAurasOnlyAffectYou"])?
        || (skill.buffs.iter()).any(|b| b.effect_type == EffectType::AuraDebuff)
    {
        return Ok(());
    }
    gathered.debuffs.merge(&buff.name, extra);
    Ok(())
}

pub(super) fn curse(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    skill: &LoopSkill,
    buff: &SkillBuff,
    types: CurseTypes,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let self_cast = VarId::from_pob(&format!("SelfCast{}", compact(&buff.name)));
    ctx.set_condition(
        ActorRef::Player,
        self_cast,
        !(types.triggered || types.aura),
    )?;
    let with_skill = player.with(skill);
    let hexproof = player.enemy().flag(ctx, &["Hexproof"])?
        && !player.on().flag(ctx, &["CursesIgnoreHexproof"])?
        && !skill.data.ignore_curse_limit
        && !skill.data.ignore_hexproof;
    if !(types.mark || (player.mode.is_effective() && !hexproof)) {
        return Ok(());
    }
    let ignores_limit = !types.mark
        && (with_skill.flag(ctx, &["CursesIgnoreCurseLimit"])?
            || skill.data.ignore_curse_limit
            || skill
                .on_nil(player)
                .flag(ctx, &["CursesIgnoreCurseLimit"])?);
    let socketed_limit = with_skill.flag(ctx, &["SocketedCursesAdditionalLimit"])?;
    let mult = curse_scale(ctx, player, skill, types)?;
    let mods = scaled(ctx, &buff.mods, mult, Rounding::Nearest)?;
    let (enemy_mods, player_mods) = if buff.effect_type == EffectType::CurseBuff {
        let inc = with_skill.sum(ctx, &["BuffEffectOnSelf"])?;
        let more = with_skill.more(ctx, &["BuffEffectOnSelf"])?;
        let scale = Scaler::new(inc, more).factor();
        (Vec::new(), scaled(ctx, &mods, scale, Rounding::Nearest)?)
    } else {
        (mods, Vec::new())
    };
    gathered.read_scale_of(skill);
    gathered.curses.push(Curse {
        name: buff.name.clone(),
        mark: types.mark,
        ally: false,
        ignores_limit,
        socketed_limit,
        enemy_mods,
        player_mods,
    });
    Ok(())
}

fn curse_scale(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    skill: &LoopSkill,
    types: CurseTypes,
) -> Result<f64, CalcError> {
    let mut inc =
        skill.on().sum(ctx, &["CurseEffect"])? + player.enemy().sum(ctx, &["CurseEffectOnSelf"])?;
    if types.aura {
        inc += skill.on().sum(ctx, &["AuraEffect"])?;
    }
    let mut more = skill.on().more(ctx, &["CurseEffect"])? * skill.on().magnitude(ctx)?;
    if !types.mark {
        more *= player.enemy().more(ctx, &["CurseEffectOnSelf"])?;
    }
    if types.aura && player.on().flag(ctx, &["SelfAurasOnlyAffectYou"])? {
        return Ok(0.0);
    }
    Ok(Scaler::new(inc, more).factor())
}

#[derive(Default)]
pub(super) struct Slotted {
    curses: Vec<Curse>,
    order: Vec<usize>,
}

pub(super) fn fill_slots(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    gathered: &mut Gathered,
) -> Result<Slotted, CalcError> {
    if !player.on().list(ctx, "ExtraCurse")?.is_empty() {
        gathered.unsupported("perform.extra_curses");
    }
    let mut curses = std::mem::take(&mut gathered.curses);
    ally_curses(ctx, player, &mut curses, gathered)?;
    if curses.is_empty() {
        return Ok(Slotted::default());
    }
    if player
        .on()
        .flag(ctx, &["CurseLimitIsMaximumPowerCharges"])?
        || super::unmodelled::reads_unmodelled(ctx, &[player.store], &LIMIT_READS)?
    {
        gathered.unsupported(super::unmodelled::MECHANIC);
    }
    let limits = Limits {
        curses: player.on().sum_base(ctx, "EnemyCurseLimit")?,
        marks: player.on().sum_base(ctx, "EnemyMarkLimit")?,
        socketed: player.on().sum_base(ctx, "SocketedCursesHexLimitValue")?,
    };
    let skipped = if player.on().flag(ctx, &["SelfAurasOnlyAffectYou"])? {
        gathered.aura_first_buffs.as_slice()
    } else {
        &[]
    };
    ctx.charge_iter(curses.len().saturating_mul(curses.len()))?;
    let Slots {
        order,
        needs_priority,
        ally_order,
    } = slots::fill(&curses, limits, skipped);
    if needs_priority {
        gathered.unsupported("perform.curse_priority");
    }
    if ally_order {
        gathered.unsupported("party.order");
    }
    Ok(Slotted { curses, order })
}

/// The allies' curses, after the player's: each at priority 0, scaled by its effect and, unless
/// a mark, the enemy's `More(CurseEffectOnSelf)`, rounded to nearest; in name order.
fn ally_curses(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    curses: &mut Vec<Curse>,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let count = (ctx.state().party().curse.group("Curse")).map_or(0, |group| group.named.len());
    if count == 0 {
        return Ok(());
    }
    ctx.charge_iter(count)?;
    let more = player.enemy().more(ctx, &["CurseEffectOnSelf"])?;
    gathered.ally_curses = true;
    let Some(group) = ctx.state().party().curse.group("Curse") else {
        return Ok(());
    };
    for (name, curse) in &group.named {
        let Some(effect) = curse.effect.number() else {
            gathered.unsupported(party::UNREADABLE_MECHANIC);
            continue;
        };
        let mult = effect / 100.0 * if curse.mark { 1.0 } else { more };
        curses.push(Curse {
            name: name.as_str().into(),
            mark: curse.mark,
            ally: true,
            enemy_mods: scaled(ctx, &curse.mods, mult, Rounding::Nearest)?,
            ..Curse::default()
        });
    }
    Ok(())
}

pub(super) fn apply(
    ctx: &mut StageCtx<'_>,
    slotted: &Slotted,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    for debuff in std::mem::take(&mut gathered.debuffs).into_vec() {
        super::check_added(ctx, &debuff.mods, gathered)?;
        for modifier in debuff.mods {
            ctx.add_mod(ActorRef::Enemy, modifier)?;
        }
    }
    let slots: Vec<&Curse> = (slotted.order.iter())
        .filter_map(|&at| slotted.curses.get(at))
        .collect();
    let on_enemy = slots.iter().filter(|curse| !curse.mark).count();
    let on_enemy = u32::try_from(on_enemy).map_or(f64::from(u32::MAX), f64::from);
    ctx.set_multiplier(ActorRef::Player, VarId::from_pob("CurseOnEnemy"), on_enemy)?;
    for curse in slots {
        ctx.set_condition(ActorRef::Enemy, VarId::from_pob("Cursed"), true)?;
        if curse.mark {
            ctx.set_condition(ActorRef::Enemy, VarId::from_pob("Marked"), true)?;
        }
        super::check_added(ctx, &curse.enemy_mods, gathered)?;
        super::check_added(ctx, &curse.player_mods, gathered)?;
        for modifier in &curse.enemy_mods {
            ctx.add_mod(ActorRef::Enemy, modifier.clone())?;
        }
        for modifier in &curse.player_mods {
            ctx.add_mod(ActorRef::Player, modifier.clone())?;
        }
    }
    Ok(())
}

impl LoopSkill {
    fn on_nil<'p>(&self, player: &'p Player) -> On<'p> {
        On {
            store: self.store,
            cfg: &player.nil,
        }
    }
}

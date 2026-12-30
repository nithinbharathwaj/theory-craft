// Behaviour reference: CalcPerform.lua calcs.perform § the skill buff loop: an aura an ally's
// outshines (line 2527), an aura debuff an ally's outshines (lines 2690-2692); § the allies'
// other effects, auras, aura debuffs, warcries and links (lines 3045-3166); § the allies' extra
// auras (lines 3453-3464) @ 868135ae

use std::collections::BTreeMap;

use tc_core::model::{Modifier, VarId};
use tc_moddb::Rounding;

use super::{Gathered, Player, SELF_AURA_EFFECT, affected_by, check_added, compact, scaled};
use crate::party::{self, AllyBuff, Group, PartyMembers};
use crate::{ActorRef, CalcError, StageCtx};

const OTHER_SCALE: [&str; 2] = ["BuffEffectOnSelf", "AuraEffectOnSelf"];
const CANNOT_AFFECT_SELF: &str = "AlliesAurasCannotAffectSelf";

pub(super) fn outshines(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    name: &str,
    mult: f64,
    gathered: &mut Gathered,
) -> Result<bool, CalcError> {
    let party = ctx.state().shared_party();
    let Some(aura) = party
        .aura
        .group("Aura")
        .and_then(|aura| aura.named.get(name))
    else {
        return Ok(false);
    };
    gathered.read_name(CANNOT_AFFECT_SELF.to_owned());
    if player.on().flag(ctx, &[CANNOT_AFFECT_SELF])? {
        return Ok(false);
    }
    Ok(effect_above(aura, mult, gathered))
}

pub(super) fn debuff_outshines(
    ctx: &StageCtx<'_>,
    name: &str,
    mult: f64,
    gathered: &mut Gathered,
) -> bool {
    let party = ctx.state().party();
    let debuff = party.aura.group("AuraDebuff");
    debuff
        .and_then(|debuff| debuff.named.get(name))
        .is_some_and(|debuff| effect_above(debuff, mult, gathered))
}

fn effect_above(ally: &AllyBuff, mult: f64, gathered: &mut Gathered) -> bool {
    let effect = ally.effect.number();
    if effect.is_none() {
        gathered.unsupported(party::UNREADABLE_MECHANIC);
    }
    effect.is_some_and(|effect| effect / 100.0 > mult)
}

pub(super) fn merge(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let party = ctx.state().shared_party();
    if let Some(other) = party.aura.group("otherEffects") {
        other_effects(ctx, player, other, gathered)?;
    }
    if let Some(auras) = party.aura.group("Aura") {
        gathered.read_name(CANNOT_AFFECT_SELF.to_owned());
        if !player.on().flag(ctx, &[CANNOT_AFFECT_SELF])? {
            apply_each(ctx, &auras.named, Kind::Aura, gathered)?;
            apply_each(ctx, &auras.vaal, Kind::VaalAura, gathered)?;
        }
    }
    if player.mode.is_effective()
        && let Some(debuffs) = party.aura.group("AuraDebuff")
    {
        apply_each(ctx, &debuffs.named, Kind::AuraDebuff, gathered)?;
        apply_each(ctx, &debuffs.vaal, Kind::AuraDebuff, gathered)?;
    }
    if let Some(warcries) = party.warcry.group("Warcry") {
        apply_each(ctx, &warcries.named, Kind::Warcry, gathered)?;
    }
    if let Some(links) = party.link.group("Link") {
        apply_each(ctx, &links.named, Kind::Link, gathered)?;
    }
    Ok(())
}

fn other_effects(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    other: &Group,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    ctx.charge_iter(other.named.len())?;
    gathered.scale_stores.push(player.store);
    for (name, buff) in &other.named {
        ctx.set_condition(ActorRef::Player, affected_by(name), true)?;
        let inc = player.on().sum(ctx, &OTHER_SCALE)?;
        let more = player.on().more(ctx, &OTHER_SCALE)?;
        let Some(effect) = buff.effect.number() else {
            gathered.unsupported(party::UNREADABLE_MECHANIC);
            continue;
        };
        let src = scaled(
            ctx,
            &buff.mods,
            (effect + inc) / 100.0 * more,
            Rounding::Truncate,
        )?;
        gathered.buffs.merge(name, src);
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Aura,
    VaalAura,
    AuraDebuff,
    Warcry,
    Link,
}

impl Kind {
    fn affected(self) -> Option<&'static str> {
        match self {
            Self::Aura | Self::VaalAura => Some("AffectedByAura"),
            Self::Warcry => Some("AffectedByWarcry"),
            Self::Link => Some("AffectedByLink"),
            Self::AuraDebuff => None,
        }
    }
}

fn apply_each(
    ctx: &mut StageCtx<'_>,
    entries: &BTreeMap<String, AllyBuff>,
    kind: Kind,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    ctx.charge_iter(entries.len())?;
    let mut seen: Vec<String> = Vec::new();
    let on = if kind == Kind::AuraDebuff {
        ActorRef::Enemy
    } else {
        ActorRef::Player
    };
    for (name, buff) in entries {
        let compact = compact(name);
        if seen.contains(&compact) {
            gathered.unsupported("party.order");
        }
        seen.push(compact);
        if !ctx.state().condition(on, &affected_by(name))? {
            apply_one(ctx, name, buff, kind, gathered)?;
        }
    }
    Ok(())
}

fn apply_one(
    ctx: &mut StageCtx<'_>,
    name: &str,
    buff: &AllyBuff,
    kind: Kind,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    if let Some(affected) = kind.affected() {
        ctx.set_condition(ActorRef::Player, VarId::from_pob(affected), true)?;
    }
    if kind == Kind::VaalAura {
        let rest = name.get(5..).unwrap_or_default();
        ctx.set_condition(ActorRef::Player, affected_by(rest), true)?;
    }
    if kind == Kind::AuraDebuff {
        ctx.set_condition(ActorRef::Enemy, affected_by(name), true)?;
    }
    ctx.set_condition(ActorRef::Player, affected_by(name), true)?;
    let Some(effect) = buff.effect.number() else {
        gathered.unsupported(party::UNREADABLE_MECHANIC);
        return Ok(());
    };
    if kind == Kind::Warcry && buff.mods.iter().any(|m| m.tags.is_empty()) {
        gathered.unsupported(party::UNREADABLE_MECHANIC);
        return Ok(());
    }
    let src = scaled(ctx, &buff.mods, effect / 100.0, Rounding::Truncate)?;
    if kind == Kind::AuraDebuff {
        gathered.debuffs.merge(name, src);
    } else {
        gathered.buffs.merge(name, src);
    }
    Ok(())
}

pub(super) fn extra_auras(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let party = ctx.state().shared_party();
    let Some(extra) = party.aura.group("extraAura") else {
        return Ok(());
    };
    if !extra.vaal.is_empty() {
        gathered.unsupported(party::UNREADABLE_MECHANIC);
    }
    ctx.charge_iter(extra.named.len())?;
    for buff in extra.named.values() {
        let scale = player.on().plain(ctx, &SELF_AURA_EFFECT)?;
        gathered.extra_aura_scaled = true;
        check_added(ctx, &buff.mods, gathered)?;
        for modifier in &buff.mods {
            ctx.scale_add_mod(ActorRef::Player, Modifier::clone(modifier), scale)?;
        }
    }
    Ok(())
}

pub(super) fn reach_a_minion(party: &PartyMembers) -> bool {
    let has =
        |group: Option<&Group>| group.is_some_and(|g| !g.named.is_empty() || !g.vaal.is_empty());
    ["otherEffects", "Aura", "extraAura"]
        .iter()
        .any(|name| has(party.aura.group(name)))
        || has(party.warcry.group("Warcry"))
        || has(party.link.group("Link"))
}

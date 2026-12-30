//! The buffs and auras the player's skills put on the player, `perform.buffs`: heralds and
//! self-affecting auras counted, each skill's `Buff`, `Guard` and `Aura` effects scaled and
//! merged by name, the guard slots, then every buff and extra aura added to the ModDB (design
//! note 0022 §3); the debuffs and curses put on the enemy (design note 0026).

// Behaviour reference: CalcPerform.lua calcs.perform § heralds and auras affecting self
// (lines 2198-2212), § the skill buff loop: Buff, Guard and Aura (lines 2340-2640), § guard
// buffs and buff application (lines 3340-3375), § extra auras (lines 3416-3437);
// calcs.getSkillBuffs (lines 121-131) @ 868135ae

mod allies;
mod curses;
mod merge;

use tc_core::calc::scaler::Scaler;
use tc_core::model::{
    EffectType, ModKind, ModName, ModValue, Modifier, SkillTypeId, TableKey, VarId,
};
use tc_data::GameData;
use tc_moddb::{ModLookup, QueryCfg, Rounding, StoreId};

use self::curses::{Curse, CurseTypes};
use self::merge::{BuffSet, GuardSlots};
use super::unmodelled;
use crate::offence::BuffMode;
use crate::stages::setup::new_mod::same_params;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, SkillBuff, SkillRef, Stage,
    StageCtx, StageId,
};

const ID: StageId = StageId::new("perform.buffs");

/// What an aura's or buff's effect on the player is scaled by, in PoB's order.
const BUFF_EFFECT: [&str; 3] = ["BuffEffect", "BuffEffectOnSelf", "BuffEffectOnPlayer"];
const BUFF_MORE: [&str; 2] = ["BuffEffect", "BuffEffectOnSelf"];
const AURA_EFFECT: [&str; 6] = [
    "AuraEffect",
    "BuffEffect",
    "BuffEffectOnSelf",
    "AuraEffectOnSelf",
    "AuraBuffEffect",
    "SkillAuraEffectOnSelf",
];
/// The scales the loop reads besides `<Name>Effect`.
const LOOP_READS: [&str; 9] = [
    "BuffEffect",
    "BuffEffectOnSelf",
    "BuffEffectOnPlayer",
    "AuraEffect",
    "AuraEffectOnSelf",
    "AuraBuffEffect",
    "SkillAuraEffectOnSelf",
    "Magnitude",
    "ExtraAuraEffect",
];
const SELF_AURA_EFFECT: [&str; 2] = ["BuffEffectOnSelf", "AuraEffectOnSelf"];
const AURAS_SPARE_ALLIES: [&str; 2] = [
    "SelfAurasCannotAffectAllies",
    "SelfAuraSkillsCannotAffectAllies",
];
/// The mods of an extra aura a totem never gets.
const NOT_FOR_TOTEMS: [&str; 3] = ["Speed", "CritMultiplier", "CritChance"];

/// The buffs and auras stage of one calculation: the player's skill buffs, guards and auras,
/// heralds and extra auras (design note 0022 §3).
#[derive(Clone, Copy, Debug)]
pub struct Buffs<'d> {
    tables: Tables<'d>,
    mode: BuffMode,
}

impl<'d> Buffs<'d> {
    /// The stage in buff mode `mode`, reading skill types from `data`.
    #[must_use]
    pub fn new(data: &'d GameData, mode: BuffMode) -> Self {
        Self {
            tables: Tables::new(data),
            mode,
        }
    }
}

/// The skill types the loop reads; a type the data lacks matches no skill.
struct Types {
    herald: Option<SkillTypeId>,
    aura: Option<SkillTypeId>,
    aura_affects_enemies: Option<SkillTypeId>,
    generates_remnants: Option<SkillTypeId>,
    mark: Option<SkillTypeId>,
    triggered: Option<SkillTypeId>,
}

impl Types {
    fn new(tables: Tables<'_>) -> Result<Self, CalcError> {
        let id = |name| -> Result<Option<SkillTypeId>, CalcError> {
            Ok(tables
                .optional_constant("SkillType", name)?
                .and_then(SkillTypeId::from_pob))
        };
        Ok(Self {
            herald: id("Herald")?,
            aura: id("Aura")?,
            aura_affects_enemies: id("AuraAffectsEnemies")?,
            generates_remnants: id("GeneratesRemnants")?,
            mark: id("Mark")?,
            triggered: id("Triggered")?,
        })
    }
}

/// A store and the cfg it is queried with.
#[derive(Clone, Copy)]
struct On<'c> {
    store: StoreId,
    cfg: &'c QueryCfg,
}

impl On<'_> {
    fn sum(self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<f64, CalcError> {
        let names = mod_names(names);
        ctx.query(|world, budget| world.sum(self.store, ModKind::Inc, self.cfg, &names, budget))
    }

    fn sum_base(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<f64, CalcError> {
        let names = mod_names(&[name]);
        ctx.query(|world, budget| world.sum(self.store, ModKind::Base, self.cfg, &names, budget))
    }

    fn more(self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<f64, CalcError> {
        let names = mod_names(names);
        ctx.query(|world, budget| world.more(self.store, self.cfg, &names, budget))
    }

    fn flag(self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<bool, CalcError> {
        let names = mod_names(names);
        ctx.query(|world, budget| world.flag(self.store, self.cfg, &names, budget))
    }

    fn condition(self, ctx: &mut StageCtx<'_>, var: &VarId) -> Result<bool, CalcError> {
        let held = ctx.query(|world, budget| {
            world.condition(self.store, var, self.cfg, ModLookup::VarsAndMods, budget)
        })?;
        Ok(held == Some(true))
    }

    /// `(1 + Sum("INC", names…) / 100) × More(more…) × calcLib.mod(…, "Magnitude")`.
    fn effect(
        self,
        ctx: &mut StageCtx<'_>,
        names: &[&str],
        more: &[&str],
    ) -> Result<f64, CalcError> {
        let inc = self.sum(ctx, names)?;
        let more = self.more(ctx, more)? * self.magnitude(ctx)?;
        Ok(Scaler::new(inc, more).factor())
    }

    /// `calcLib.mod(store, cfg, "Magnitude")`.
    fn magnitude(self, ctx: &mut StageCtx<'_>) -> Result<f64, CalcError> {
        self.plain(ctx, &["Magnitude"])
    }

    /// `(1 + Sum("INC", names…) / 100) × More(names…)`.
    fn plain(self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<f64, CalcError> {
        let inc = self.sum(ctx, names)?;
        Ok(Scaler::new(inc, self.more(ctx, names)?).factor())
    }

    /// `List(cfg, name)`: the mod each value's `mod` holds, with the value table.
    fn list(
        self,
        ctx: &mut StageCtx<'_>,
        name: &str,
    ) -> Result<Vec<(Option<Modifier>, ModValue)>, CalcError> {
        let names = mod_names(&[name]);
        let values = ctx.query(|world, budget| {
            let values = world.list(self.store, self.cfg, &names, budget)?;
            Ok(values
                .into_iter()
                .map(|v| v.into_owned())
                .collect::<Vec<_>>())
        })?;
        Ok(values
            .into_iter()
            .map(|value| {
                let nested = match &value {
                    ModValue::Table(table) => table.nested_mod().cloned(),
                    _ => None,
                };
                (nested, value)
            })
            .collect())
    }
}

fn mod_names(names: &[&str]) -> Vec<ModName> {
    names.iter().map(|name| ModName::from_pob(name)).collect()
}

/// One active skill as the loop reads it.
struct LoopSkill {
    store: StoreId,
    cfg: QueryCfg,
    totem: bool,
    data: LoopData,
    types: Box<[SkillTypeId]>,
    buffs: Box<[SkillBuff]>,
}

/// The skill data keys the loop reads, each as Lua's truth value.
#[derive(Clone, Copy)]
struct LoopData {
    buff_not_player: bool,
    allow_totem_buff: bool,
    not_a_buff: bool,
    aura_cannot_affect_self: bool,
    ignore_curse_limit: bool,
    ignore_hexproof: bool,
    stack_count: Option<f64>,
}

impl LoopSkill {
    fn of(ctx: &mut StageCtx<'_>, index: usize) -> Result<Option<Self>, CalcError> {
        let Some(effect) = ctx.state().effects().get(index) else {
            return Ok(None);
        };
        let skill = &effect.skill;
        let (types, buffs) = (skill.types.clone(), skill.buffs.clone());
        let heap = skill.heap_bytes();
        let mod_list: SkillRef = skill.mod_list.clone();
        let store = ctx.state().skill(&mod_list)?.mod_list();
        let calc = ctx.state().skill_calc(&mod_list)?;
        let data = LoopData {
            buff_not_player: calc.data.truthy("buffNotPlayer"),
            allow_totem_buff: calc.data.truthy("allowTotemBuff"),
            not_a_buff: calc.data.truthy("thisIsNotABuff"),
            aura_cannot_affect_self: calc.data.truthy("auraCannotAffectSelf"),
            ignore_curse_limit: calc.data.truthy("ignoreCurseLimit"),
            ignore_hexproof: calc.data.truthy("ignoreHexproof"),
            stack_count: calc.data.number("stackCount"),
        };
        let (totem, cfg) = (calc.flags.contains("totem"), calc.cfg().clone());
        ctx.reserve_bytes(heap)?;
        Ok(Some(Self {
            store,
            cfg,
            totem,
            data,
            types,
            buffs,
        }))
    }

    fn has(&self, kind: Option<SkillTypeId>) -> bool {
        kind.is_some_and(|kind| self.types.contains(&kind))
    }

    fn on(&self) -> On<'_> {
        On {
            store: self.store,
            cfg: &self.cfg,
        }
    }

    fn curse_types(&self, types: &Types) -> CurseTypes {
        CurseTypes {
            mark: self.has(types.mark),
            aura: self.has(types.aura),
            triggered: self.has(types.triggered),
        }
    }
}

/// What the loop gathers, and the mechanics it meets that it does not model, each once.
#[derive(Default)]
struct Gathered {
    buffs: BuffSet,
    guards: BuffSet,
    debuffs: BuffSet,
    curses: Vec<Curse>,
    aura_first_buffs: Vec<Box<str>>,
    unsupported: Vec<&'static str>,
    /// The skill stores a buff's scale was read from, and the `<Name>Effect` names read.
    scale_stores: Vec<StoreId>,
    own_effects: Vec<String>,
    /// Whether an extra aura was scaled by the player's effect on self.
    extra_aura_scaled: bool,
    ally_curses: bool,
    against_enemy: bool,
}

impl Gathered {
    fn unsupported(&mut self, mechanic: &'static str) {
        if !self.unsupported.contains(&mechanic) {
            self.unsupported.push(mechanic);
        }
    }

    fn read_scale_of(&mut self, skill: &LoopSkill) {
        if !self.scale_stores.contains(&skill.store) {
            self.scale_stores.push(skill.store);
        }
    }

    fn read_name(&mut self, name: String) {
        if !self.own_effects.contains(&name) {
            self.own_effects.push(name);
        }
    }
}

/// The player's ModDB, queried with PoB's `nil` cfg, and what the loop reads of the env.
struct Player {
    store: StoreId,
    enemy: StoreId,
    nil: QueryCfg,
    main_totem: bool,
    mode: BuffMode,
}

impl Player {
    fn on(&self) -> On<'_> {
        On {
            store: self.store,
            cfg: &self.nil,
        }
    }

    fn enemy(&self) -> On<'_> {
        On {
            store: self.enemy,
            cfg: &self.nil,
        }
    }

    fn with<'s>(&self, skill: &'s LoopSkill) -> On<'s> {
        On {
            store: self.store,
            cfg: &skill.cfg,
        }
    }
}

impl Buffs<'_> {
    /// The buffs of one skill.
    fn skill_buffs(
        &self,
        ctx: &mut StageCtx<'_>,
        player: &Player,
        skill: &LoopSkill,
        gathered: &mut Gathered,
    ) -> Result<(), CalcError> {
        if self.mode.has_buffs()
            && skill.has(self.types()?.generates_remnants)
            && skill.on().sum_base(ctx, "BreachFlameChaosGain")? > 0.0
        {
            gathered.unsupported("perform.remnant_buffs");
        }
        for buff in &skill.buffs {
            if let Some(var) = &buff.tag.cond
                && !skill.on().condition(ctx, var)?
            {
                continue;
            }
            if let Some(var) = &buff.tag.enemy_cond
                && !player.enemy().condition(ctx, var)?
            {
                continue;
            }
            self.one_buff(ctx, player, skill, buff, gathered)?;
        }
        Ok(())
    }

    fn one_buff(
        &self,
        ctx: &mut StageCtx<'_>,
        player: &Player,
        skill: &LoopSkill,
        buff: &SkillBuff,
        gathered: &mut Gathered,
    ) -> Result<(), CalcError> {
        let has_buffs = self.mode.has_buffs();
        let allow_totem = if buff.from_active_skill {
            skill.data.allow_totem_buff
        } else {
            buff.tag.allow_totem_buff
        };
        let on_player = !skill.totem || allow_totem;
        match buff.effect_type {
            EffectType::Buff if has_buffs && on_player => {
                buff_on_player(ctx, player, skill, buff, gathered)
            }
            EffectType::Guard if has_buffs && on_player => {
                guard_on_player(ctx, player, skill, buff, gathered)
            }
            EffectType::Aura if has_buffs => aura_on_player(ctx, player, skill, buff, gathered),
            EffectType::Warcry if has_buffs => {
                gathered.unsupported("perform.warcry_buffs");
                Ok(())
            }
            EffectType::Debuff | EffectType::AuraDebuff => {
                gathered.against_enemy = true;
                curses::debuff(ctx, player, skill, buff, gathered)
            }
            EffectType::Curse | EffectType::CurseBuff => {
                gathered.against_enemy = true;
                let types = skill.curse_types(&self.types()?);
                curses::curse(ctx, player, skill, buff, types, gathered)
            }
            EffectType::Buff
            | EffectType::Guard
            | EffectType::Aura
            | EffectType::Warcry
            | EffectType::Link
            | EffectType::Global => Ok(()),
        }
    }

    fn types(&self) -> Result<Types, CalcError> {
        Types::new(self.tables)
    }

    /// Multipliers `Herald` and `AuraAffectingSelf`, condition `AffectedByHerald`: one per
    /// skill name.
    fn count_heralds_and_auras(&self, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
        let types = self.types()?;
        let mut heralds: Vec<Box<str>> = Vec::new();
        let mut auras: Vec<Box<str>> = Vec::new();
        for effect in ctx.state().effects() {
            let calc = ctx.state().skill_calc(&effect.skill.mod_list)?;
            let name = calc.cfg().skill.name.clone().unwrap_or_default();
            let has = |kind: Option<SkillTypeId>| {
                kind.is_some_and(|kind| effect.skill.types.contains(&kind))
            };
            if has(types.herald) {
                if !heralds.contains(&name) {
                    heralds.push(name);
                }
            } else if has(types.aura)
                && !has(types.aura_affects_enemies)
                && !calc.data.truthy("auraCannotAffectSelf")
                && !auras.contains(&name)
            {
                auras.push(name);
            }
        }
        ctx.charge_iter(heralds.len() + auras.len())?;
        add_to_multiplier(ctx, "Herald", heralds.len())?;
        if !heralds.is_empty() {
            ctx.set_condition(ActorRef::Player, VarId::from_pob("AffectedByHerald"), true)?;
        }
        add_to_multiplier(ctx, "AuraAffectingSelf", auras.len())
    }
}

/// `modDB.multipliers[name] = (modDB.multipliers[name] or 0) + count`, for a count over 0.
fn add_to_multiplier(ctx: &mut StageCtx<'_>, name: &str, count: usize) -> Result<(), CalcError> {
    if count == 0 {
        return Ok(());
    }
    let var = VarId::from_pob(name);
    let held = ctx.state().multiplier(ActorRef::Player, &var)?;
    let count = u32::try_from(count).map_or(f64::from(u32::MAX), f64::from);
    ctx.set_multiplier(ActorRef::Player, var, held + count)
}

/// `"AffectedBy"..name:gsub(" ", "")`.
fn affected_by(name: &str) -> VarId {
    VarId::from_pob(&format!("AffectedBy{}", compact(name)))
}

/// `mods` scaled by `scale`, as `ScaleAddList` adds them to a new list.
fn scaled(
    ctx: &StageCtx<'_>,
    mods: &[Modifier],
    scale: f64,
    rounding: Rounding,
) -> Result<Vec<Modifier>, CalcError> {
    mods.iter()
        .map(|modifier| ctx.scaled(modifier.clone(), scale, rounding))
        .collect()
}

/// A `Buff` on the player: the store PoB queries is the skill mod list for the skill's own
/// buff, else the ModDB with a `nil` cfg.
fn buff_on_player(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    skill: &LoopSkill,
    buff: &SkillBuff,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let active = buff.from_active_skill;
    let not_player = buff.tag.apply_not_player || (active && skill.data.buff_not_player);
    let remnants_affect_allies =
        buff.tag.remnant && skill.on().flag(ctx, &["RemnantsAffectAllies"])?;
    if not_player || remnants_affect_allies {
        return Ok(());
    }
    ctx.set_condition(ActorRef::Player, affected_by(&buff.name), true)?;
    let store = if active { skill.on() } else { player.on() };
    let own = On {
        store: skill.store,
        cfg: store.cfg,
    };
    let own_effect = format!("{}Effect", compact(&buff.name));
    let inc = store.sum(ctx, &BUFF_EFFECT)? + own.sum(ctx, &[&own_effect])?;
    let more = store.more(ctx, &BUFF_MORE)? * store.magnitude(ctx)?;
    let src = scaled(
        ctx,
        &buff.mods,
        Scaler::new(inc, more).factor(),
        Rounding::Truncate,
    )?;
    gathered.read_scale_of(skill);
    if !gathered.own_effects.contains(&own_effect) {
        gathered.own_effects.push(own_effect);
    }
    gathered.buffs.merge(&buff.name, src);
    if skill.data.not_a_buff {
        gathered.buffs.mark_not_buff(&buff.name);
    }
    Ok(())
}

/// A `Guard` on the player, gathered for the guard slots.
fn guard_on_player(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    skill: &LoopSkill,
    buff: &SkillBuff,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let active = buff.from_active_skill;
    if buff.tag.apply_not_player || (active && skill.data.buff_not_player) {
        return Ok(());
    }
    let store = if active { skill.on() } else { player.on() };
    let scale = store.effect(ctx, &BUFF_EFFECT, &BUFF_MORE)?;
    let src = scaled(ctx, &buff.mods, scale, Rounding::Truncate)?;
    gathered.read_scale_of(skill);
    gathered.guards.merge(&buff.name, src);
    Ok(())
}

/// An `Aura` on the player, with the `ExtraAuraEffect` mods the player's ModDB lists for the
/// skill.
fn aura_on_player(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    skill: &LoopSkill,
    buff: &SkillBuff,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let extra = extra_mods(ctx, player.with(skill), "ExtraAuraEffect")?;
    if !skill.data.aura_cannot_affect_self {
        let scale = skill.on().effect(ctx, &AURA_EFFECT, &AURA_EFFECT)?;
        gathered.read_scale_of(skill);
        if !allies::outshines(ctx, player, &buff.name, scale, gathered)? {
            aura_on_self(ctx, buff, &extra, scale, gathered)?;
        }
    }
    if player.main_totem && !player.on().flag(ctx, &AURAS_SPARE_ALLIES)? {
        gathered.unsupported("perform.totem_auras");
    }
    curses::aura_extra_debuff(ctx, player, skill, buff, gathered)
}

fn aura_on_self(
    ctx: &mut StageCtx<'_>,
    buff: &SkillBuff,
    extra: &[Modifier],
    scale: f64,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    ctx.set_condition(ActorRef::Player, VarId::from_pob("AffectedByAura"), true)?;
    if buff.name.starts_with("Vaal") {
        let rest = buff.name.get(5..).unwrap_or_default();
        ctx.set_condition(ActorRef::Player, affected_by(rest), true)?;
    }
    ctx.set_condition(ActorRef::Player, affected_by(&buff.name), true)?;
    let mut src = scaled(ctx, &buff.mods, scale, Rounding::Truncate)?;
    src.extend(scaled(ctx, extra, scale, Rounding::Truncate)?);
    gathered.buffs.merge(&buff.name, src);
    Ok(())
}

/// `name:gsub(" ", "")`.
fn compact(name: &str) -> String {
    name.chars().filter(|c| *c != ' ').collect()
}

/// `ExtraAuraEffect` or `ExtraAuraDebuffEffect`, as `name` says: each listed mod, copied,
/// with the value of a later mod of the same parameters added into the first.
fn extra_mods(ctx: &mut StageCtx<'_>, on: On<'_>, name: &str) -> Result<Vec<Modifier>, CalcError> {
    let mut extra: Vec<Modifier> = Vec::new();
    for (modifier, _) in on.list(ctx, name)? {
        let Some(modifier) = modifier else { continue };
        ctx.charge_iter(extra.len())?;
        match extra.iter_mut().find(|held| same_params(held, &modifier)) {
            Some(held) => {
                if let (ModValue::Number(sum), ModValue::Number(add)) =
                    (&mut held.value, &modifier.value)
                {
                    *sum += add;
                }
            }
            None => extra.push(modifier),
        }
    }
    Ok(extra)
}

/// The curse slots, the guard slots, then every buff added to the ModDB, counting
/// `BuffOnSelf`, then the debuffs and curses added to the enemy.
fn apply(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let curse_slots = curses::fill_slots(ctx, player, gathered)?;
    let mut buffs = std::mem::take(&mut gathered.buffs);
    let guards = GuardSlots::of(std::mem::take(&mut gathered.guards));
    if guards.ambiguous {
        gathered.unsupported("perform.guard_order");
    }
    if guards.non_vaal {
        let var = VarId::from_pob("AffectedByNonVaalGuardSkill");
        ctx.set_condition(ActorRef::Player, var, true)?;
    }
    for guard in guards.slots {
        let var = VarId::from_pob("AffectedByGuardSkill");
        ctx.set_condition(ActorRef::Player, var, true)?;
        ctx.set_condition(ActorRef::Player, affected_by(&guard.name), true)?;
        buffs.merge(&guard.name, guard.mods);
    }
    let mut on_self = 0;
    for buff in buffs.into_vec() {
        check_added(ctx, &buff.mods, gathered)?;
        for modifier in buff.mods {
            ctx.add_mod(ActorRef::Player, modifier)?;
        }
        if !buff.not_buff {
            on_self += 1;
        }
    }
    add_to_multiplier(ctx, "BuffOnSelf", on_self)?;
    curses::apply(ctx, &curse_slots, gathered)
}

/// Notes a `Keystone` mod among `mods`, which PoB merges again after the buffs, and a read of a
/// value a later step sets.
fn check_added(
    ctx: &mut StageCtx<'_>,
    mods: &[Modifier],
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    let keystone = ModName::from_pob("Keystone");
    if mods.iter().any(|m| m.name == keystone) {
        gathered.unsupported("perform.buff_keystones");
    }
    if unmodelled::added_reads(ctx, mods)? {
        gathered.unsupported(unmodelled::MECHANIC);
    }
    Ok(())
}

/// Each `ExtraAura` mod that is not `onlyAllies`, scaled by the player's buff and aura effect
/// on self and added one at a time, each counting `BuffOnSelf` unless it is `notBuff`.
fn extra_auras(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    for (modifier, value) in player.on().list(ctx, "ExtraAura")? {
        let switch = |name: &str| match &value {
            ModValue::Table(table) => table
                .get(&TableKey::Str(name.into()))
                .is_some_and(|v| !matches!(v, ModValue::Bool(false))),
            _ => false,
        };
        let (only_allies, not_buff) = (switch("onlyAllies"), switch("notBuff"));
        let Some(modifier) = modifier else { continue };
        let name = modifier.name.to_pob();
        if !only_allies {
            let scale = player.on().plain(ctx, &SELF_AURA_EFFECT)?;
            gathered.extra_aura_scaled = true;
            check_added(ctx, std::slice::from_ref(&modifier), gathered)?;
            ctx.scale_add_mod(ActorRef::Player, modifier, scale)?;
            if !not_buff {
                add_to_multiplier(ctx, "BuffOnSelf", 1)?;
            }
        }
        if player.main_totem
            && !NOT_FOR_TOTEMS.contains(&name.as_str())
            && !player.on().flag(ctx, &["SelfAurasCannotAffectAllies"])?
        {
            gathered.unsupported("perform.totem_auras");
        }
    }
    Ok(())
}

/// Notes a scale the loop or the extra auras read from a mod that reads a variable PoB has set
/// by then and the engine does not model. The loop runs before charges and `doActorMisc`; the
/// extra auras run after charges and curses.
fn check_scale_reads(
    ctx: &mut StageCtx<'_>,
    player: &Player,
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    if !gathered.scale_stores.is_empty() || gathered.against_enemy {
        let mut stores = vec![player.store];
        stores.extend(&gathered.scale_stores);
        let own = gathered.own_effects.iter().map(String::as_str);
        let mut names: Vec<&str> = LOOP_READS.into_iter().chain(own).collect();
        if gathered.against_enemy {
            stores.push(player.enemy);
            names.extend(curses::READS);
        }
        if unmodelled::reads_before_buff_loop(ctx, &stores, &names)? {
            gathered.unsupported(unmodelled::MECHANIC);
        }
    }
    let extra: &[&str] = if gathered.extra_aura_scaled {
        &["ExtraAura", "BuffEffectOnSelf", "AuraEffectOnSelf"]
    } else {
        &["ExtraAura"]
    };
    if unmodelled::reads_unmodelled(ctx, &[player.store], extra)? {
        gathered.unsupported(unmodelled::MECHANIC);
    }
    if gathered.ally_curses
        && unmodelled::reads_unmodelled(ctx, &[player.enemy], &["CurseEffectOnSelf"])?
    {
        gathered.unsupported(unmodelled::MECHANIC);
    }
    Ok(())
}

impl Stage for Buffs<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let main = invocation.skill.as_ref();
        let (main_totem, main_minion) = match main {
            Some(main) => {
                let flags = &ctx.state().skill_calc(main)?.flags;
                (flags.contains("totem"), flags.contains("haveMinion"))
            }
            None => (false, false),
        };
        let player = Player {
            store: ctx.state().mod_db(ActorRef::Player)?,
            enemy: ctx.state().mod_db(ActorRef::Enemy)?,
            nil: QueryCfg::default(),
            main_totem,
            mode: self.mode,
        };
        if self.mode.has_buffs() {
            self.count_heralds_and_auras(ctx)?;
        }
        let mut gathered = Gathered::default();
        let aura = self.types()?.aura;
        let mut index = 0;
        while let Some(skill) = LoopSkill::of(ctx, index)? {
            if skill.has(aura)
                && let Some(first) = skill.buffs.first()
            {
                gathered.aura_first_buffs.push(first.name.clone());
            }
            self.skill_buffs(ctx, &player, &skill, &mut gathered)?;
            index += 1;
        }
        allies::merge(ctx, &player, &mut gathered)?;
        if main_minion && allies::reach_a_minion(ctx.state().party()) {
            gathered.unsupported("party.minion");
        }
        apply(ctx, &player, &mut gathered)?;
        extra_auras(ctx, &player, &mut gathered)?;
        allies::extra_auras(ctx, &player, &mut gathered)?;
        check_scale_reads(ctx, &player, &mut gathered)?;
        for mechanic in gathered.unsupported {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

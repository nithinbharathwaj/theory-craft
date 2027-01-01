// Behaviour reference: CalcPerform.lua calcs.perform § the skill buff loop: Buff and Aura
// (lines 2340-2640), § buff application (lines 3365-3375);
// calcs.getSkillBuffs (lines 121-131) @ 868135ae

mod merge;

use tc_core::calc::scaler::Scaler;
use tc_core::model::{EffectType, ModKind, ModName, ModValue, Modifier, SkillTypeId, VarId};
use tc_data::GameData;
use tc_moddb::{ModLookup, QueryCfg, StoreId};

use self::merge::BuffSet;
use super::db::Db;
use super::unmodelled;
use crate::offence::BuffMode;
use crate::stages::setup::new_mod::same_params;
use crate::stages::setup::tables::Tables;
use crate::{
    ActorRef, CalcError, DiagnosticKind, InvocationId, OutFamily, SkillBuff, SkillRef, Stage,
    StageCtx, StageId,
};

const ID: StageId = StageId::new("perform.buffs");

const BUFF_INC: [&str; 3] = ["BuffEffect", "BuffEffectOnSelf", "BuffEffectOnPlayer"];
const BUFF_MORE: [&str; 2] = ["BuffEffect", "BuffEffectOnSelf"];
const AURA_EFFECT: [&str; 6] = [
    "AuraEffect",
    "BuffEffect",
    "BuffEffectOnSelf",
    "AuraEffectOnSelf",
    "AuraBuffEffect",
    "SkillAuraEffectOnSelf",
];
const MAGNITUDE: &str = "Magnitude";
const EXTRA_AURA_EFFECT: &str = "ExtraAuraEffect";

/// The player's skill buffs, guards and auras, `perform.buffs` (design note 0022 §3).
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

impl Stage for Buffs<'_> {
    fn id(&self) -> StageId {
        ID
    }

    fn writes(&self) -> &'static [OutFamily] {
        &[]
    }

    fn run(&self, ctx: &mut StageCtx<'_>, invocation: &InvocationId) -> Result<(), CalcError> {
        let remnants = self
            .tables
            .optional_constant("SkillType", "GeneratesRemnants")?;
        let player = On {
            store: ctx.state().mod_db(ActorRef::Player)?,
            cfg: &QueryCfg::default(),
        };
        let mut loop_ = Loop {
            mode: self.mode,
            player,
            remnants: remnants.and_then(SkillTypeId::from_pob),
            buffs: BuffSet::default(),
            scale_reads: Vec::new(),
            unsupported: Vec::new(),
        };
        for index in 0..ctx.state().effects().len() {
            ctx.charge_iter(1)?;
            let Some(skill) = LoopSkill::of(ctx, index)? else {
                continue;
            };
            loop_.skill(ctx, &skill)?;
        }
        loop_.report_scale_reads(ctx, Db::of(ctx, invocation)?)?;
        loop_.apply(ctx)?;
        if player.list(ctx, "ExtraAura")?.0 > 0 {
            loop_.report("perform.extra_auras");
        }
        for mechanic in loop_.unsupported {
            ctx.diagnose(DiagnosticKind::Unsupported { mechanic })?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct On<'c> {
    store: StoreId,
    cfg: &'c QueryCfg,
}

impl On<'_> {
    fn sum(self, ctx: &mut StageCtx<'_>, kind: ModKind, names: &[&str]) -> Result<f64, CalcError> {
        let names = mod_names(names);
        ctx.query(|world, budget| world.sum(self.store, kind, self.cfg, &names, budget))
    }

    fn more(self, ctx: &mut StageCtx<'_>, names: &[&str]) -> Result<f64, CalcError> {
        let names = mod_names(names);
        ctx.query(|world, budget| world.more(self.store, self.cfg, &names, budget))
    }

    fn flag(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<bool, CalcError> {
        let names = mod_names(&[name]);
        ctx.query(|world, budget| world.flag(self.store, self.cfg, &names, budget))
    }

    fn condition(self, ctx: &mut StageCtx<'_>, var: &VarId) -> Result<bool, CalcError> {
        let held = ctx.query(|world, budget| {
            world.condition(self.store, var, self.cfg, ModLookup::VarsAndMods, budget)
        })?;
        Ok(held == Some(true))
    }

    fn scale(
        self,
        ctx: &mut StageCtx<'_>,
        inc: &[&str],
        extra_inc: f64,
        more: &[&str],
    ) -> Result<f64, CalcError> {
        let increased = self.sum(ctx, ModKind::Inc, inc)? + extra_inc;
        let magnitude = Scaler::new(
            self.sum(ctx, ModKind::Inc, &[MAGNITUDE])?,
            self.more(ctx, &[MAGNITUDE])?,
        );
        let more = self.more(ctx, more)? * magnitude.factor();
        Ok(Scaler::new(increased, more).factor())
    }

    fn list(self, ctx: &mut StageCtx<'_>, name: &str) -> Result<(usize, Vec<Modifier>), CalcError> {
        let names = mod_names(&[name]);
        ctx.query(|world, budget| {
            let values = world.list(self.store, self.cfg, &names, budget)?;
            let mods = (values.iter())
                .filter_map(|value| match &**value {
                    ModValue::Table(table) => table.nested_mod().cloned(),
                    _ => None,
                })
                .collect();
            Ok((values.len(), mods))
        })
    }
}

fn mod_names(names: &[&str]) -> Vec<ModName> {
    names.iter().map(|name| ModName::from_pob(name)).collect()
}

struct LoopSkill {
    mod_list: SkillRef,
    store: StoreId,
    cfg: QueryCfg,
    totem: bool,
    types: Box<[SkillTypeId]>,
    buffs: Box<[SkillBuff]>,
    buff_not_player: bool,
    allow_totem_buff: bool,
    not_a_buff: bool,
    aura_cannot_affect_self: bool,
}

impl LoopSkill {
    fn of(ctx: &mut StageCtx<'_>, index: usize) -> Result<Option<Self>, CalcError> {
        let Some(effect) = ctx.state().effects().get(index) else {
            return Ok(None);
        };
        let skill = &effect.skill;
        let (mod_list, heap) = (skill.mod_list.clone(), skill.heap_bytes());
        let (types, buffs) = (skill.types.clone(), skill.buffs.clone());
        let store = ctx.state().skill(&mod_list)?.mod_list();
        let calc = ctx.state().skill_calc(&mod_list)?;
        let data = |key: &str| calc.data.truthy(key);
        let loop_skill = Self {
            store,
            cfg: calc.cfg().clone(),
            totem: calc.flags.contains("totem"),
            types,
            buffs,
            buff_not_player: data("buffNotPlayer"),
            allow_totem_buff: data("allowTotemBuff"),
            not_a_buff: data("thisIsNotABuff"),
            aura_cannot_affect_self: data("auraCannotAffectSelf"),
            mod_list,
        };
        ctx.reserve_bytes(heap)?;
        Ok(Some(loop_skill))
    }

    fn on(&self) -> On<'_> {
        On {
            store: self.store,
            cfg: &self.cfg,
        }
    }
}

struct Loop<'p> {
    mode: BuffMode,
    player: On<'p>,
    remnants: Option<SkillTypeId>,
    buffs: BuffSet,
    scale_reads: Vec<(SkillRef, String)>,
    unsupported: Vec<&'static str>,
}

impl Loop<'_> {
    fn report(&mut self, mechanic: &'static str) {
        if !self.unsupported.contains(&mechanic) {
            self.unsupported.push(mechanic);
        }
    }

    fn skill(&mut self, ctx: &mut StageCtx<'_>, skill: &LoopSkill) -> Result<(), CalcError> {
        if self.mode.has_buffs()
            && self
                .remnants
                .is_some_and(|kind| skill.types.contains(&kind))
            && skill
                .on()
                .sum(ctx, ModKind::Base, &["BreachFlameChaosGain"])?
                > 0.0
        {
            self.report("perform.remnant_buffs");
        }
        let enemy = On {
            store: ctx.state().mod_db(ActorRef::Enemy)?,
            cfg: self.player.cfg,
        };
        for buff in &skill.buffs {
            ctx.charge_iter(1)?;
            if let Some(var) = &buff.tag.cond {
                if unmodelled::is_condition(var.pob_name()) {
                    self.report(unmodelled::MECHANIC);
                }
                if !skill.on().condition(ctx, var)? {
                    continue;
                }
            }
            if let Some(var) = &buff.tag.enemy_cond
                && !enemy.condition(ctx, var)?
            {
                continue;
            }
            self.buff(ctx, skill, buff)?;
        }
        Ok(())
    }

    fn buff(
        &mut self,
        ctx: &mut StageCtx<'_>,
        skill: &LoopSkill,
        buff: &SkillBuff,
    ) -> Result<(), CalcError> {
        let has_buffs = self.mode.has_buffs();
        let own = buff.from_active_skill;
        let allow_totem = if own {
            skill.allow_totem_buff
        } else {
            buff.tag.allow_totem_buff
        };
        let on_player = (!skill.totem || allow_totem)
            && !(buff.tag.apply_not_player || own && skill.buff_not_player);
        let unsupported = match buff.effect_type {
            EffectType::Buff if has_buffs && on_player => {
                return self.buff_on_player(ctx, skill, buff);
            }
            EffectType::Aura if has_buffs => return self.aura_on_player(ctx, skill, buff),
            EffectType::Guard if has_buffs && on_player => "perform.guards",
            EffectType::Warcry => "perform.warcry_buffs",
            EffectType::Debuff
            | EffectType::AuraDebuff
            | EffectType::Curse
            | EffectType::CurseBuff => "perform.curses_debuffs",
            EffectType::Buff
            | EffectType::Guard
            | EffectType::Aura
            | EffectType::Link
            | EffectType::Global => return Ok(()),
        };
        self.report(unsupported);
        Ok(())
    }

    fn buff_on_player(
        &mut self,
        ctx: &mut StageCtx<'_>,
        skill: &LoopSkill,
        buff: &SkillBuff,
    ) -> Result<(), CalcError> {
        if buff.tag.remnant && skill.on().flag(ctx, "RemnantsAffectAllies")? {
            return Ok(());
        }
        ctx.set_condition(ActorRef::Player, affected_by(&buff.name), true)?;
        let own = buff.from_active_skill;
        let store = if own { skill.on() } else { self.player };
        let own_effect = format!("{}Effect", buff.name.replace(' ', ""));
        let on_skill = On {
            store: skill.store,
            cfg: store.cfg,
        };
        let named = on_skill.sum(ctx, ModKind::Inc, &[&own_effect])?;
        let scale = store.scale(ctx, &BUFF_INC, named, &BUFF_MORE)?;
        self.read_scales(skill, Some(own_effect));
        let src = scaled(ctx, &buff.mods, scale)?;
        self.buffs.merge(&buff.name, src);
        if skill.not_a_buff {
            self.buffs.mark_not_buff(&buff.name);
        }
        Ok(())
    }

    fn aura_on_player(
        &mut self,
        ctx: &mut StageCtx<'_>,
        skill: &LoopSkill,
        buff: &SkillBuff,
    ) -> Result<(), CalcError> {
        let with_skill_cfg = On {
            store: self.player.store,
            cfg: &skill.cfg,
        };
        let extra = extra_aura_effect(ctx, with_skill_cfg)?;
        if !skill.aura_cannot_affect_self {
            let scale = skill.on().scale(ctx, &AURA_EFFECT, 0.0, &AURA_EFFECT)?;
            self.read_scales(skill, None);
            ctx.set_condition(ActorRef::Player, VarId::from_pob("AffectedByAura"), true)?;
            if let Some(rest) = buff.name.strip_prefix("Vaal") {
                let rest = rest.get(1..).unwrap_or_default();
                ctx.set_condition(ActorRef::Player, affected_by(rest), true)?;
            }
            ctx.set_condition(ActorRef::Player, affected_by(&buff.name), true)?;
            let mut src = scaled(ctx, &buff.mods, scale)?;
            src.extend(scaled(ctx, &extra, scale)?);
            self.buffs.merge(&buff.name, src);
        }
        let (debuff_effects, _) = with_skill_cfg.list(ctx, "ExtraAuraDebuffEffect")?;
        if self.mode.is_effective()
            && debuff_effects > 0
            && !self.player.flag(ctx, "SelfAurasOnlyAffectYou")?
            && !(skill.buffs.iter()).any(|b| b.effect_type == EffectType::AuraDebuff)
        {
            self.report("perform.curses_debuffs");
        }
        Ok(())
    }

    fn read_scales(&mut self, skill: &LoopSkill, own_effect: Option<String>) {
        let read = (skill.mod_list.clone(), own_effect.unwrap_or_default());
        if !self.scale_reads.contains(&read) {
            self.scale_reads.push(read);
        }
    }

    fn report_scale_reads(&mut self, ctx: &mut StageCtx<'_>, db: Db) -> Result<(), CalcError> {
        if self.scale_reads.is_empty() {
            return Ok(());
        }
        let mut names: Vec<&str> = AURA_EFFECT.to_vec();
        names.extend(["BuffEffectOnPlayer", MAGNITUDE, EXTRA_AURA_EFFECT]);
        names.extend(self.scale_reads.iter().map(|(_, name)| name.as_str()));
        let mut found = unmodelled::any_read(ctx, db, &names, |_| unmodelled::UNSET)?;
        for (skill, _) in &self.scale_reads {
            found = found || unmodelled::skill_reads(ctx, skill, &names)?;
        }
        if found {
            self.report(unmodelled::MECHANIC);
        }
        Ok(())
    }

    fn apply(&mut self, ctx: &mut StageCtx<'_>) -> Result<(), CalcError> {
        let buffs = std::mem::take(&mut self.buffs);
        let keystone = ModName::from_pob("Keystone");
        let mut on_self = 0;
        for buff in buffs.into_vec() {
            ctx.charge_iter(buff.mods.len())?;
            if buff.mods.iter().any(|m| m.name == keystone) {
                self.report("perform.buff_keystones");
            }
            for modifier in buff.mods {
                ctx.add_mod(ActorRef::Player, modifier)?;
            }
            if !buff.not_buff {
                on_self += 1;
            }
        }
        if on_self > 0 {
            let var = VarId::from_pob("BuffOnSelf");
            let held = ctx.state().multiplier(ActorRef::Player, &var)?;
            ctx.set_multiplier(ActorRef::Player, var, held + f64::from(on_self))?;
        }
        Ok(())
    }
}

fn affected_by(name: &str) -> VarId {
    VarId::from_pob(&format!("AffectedBy{}", name.replace(' ', "")))
}

fn scaled(ctx: &StageCtx<'_>, mods: &[Modifier], scale: f64) -> Result<Vec<Modifier>, CalcError> {
    mods.iter()
        .map(|modifier| ctx.scaled(modifier.clone(), scale))
        .collect()
}

fn extra_aura_effect(ctx: &mut StageCtx<'_>, on: On<'_>) -> Result<Vec<Modifier>, CalcError> {
    let mut extra: Vec<Modifier> = Vec::new();
    for modifier in on.list(ctx, EXTRA_AURA_EFFECT)?.1 {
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

//! An active skill's skill mod list: its supports' mods, its gem's level, quality and
//! corruption, its own mods and those other sources add (design note 0014 §3).

// Behaviour reference: src/Modules/CalcActiveSkill.lua getSourceGemPropertyInfo (lines 239-266),
// calcs.buildActiveSkillModList (lines 756-891) @ 868135ae. No skill level at the pin has
// `manaReservationPercent`, `damageMultiplier` or `soulPreventionDuration`, which tc-data does
// not read. src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList (lines 948-952)
// @ 60e8e7c4, for the stages of each additional projectile, and (lines 842-843) @ 60e8e7c4,
// for the level a skill a support gem grants inherits.

use tc_core::model::{ModKind, ModName, ModValue, Modifier, TableKey, VarId};
use tc_data::{Gem, Skill, SkillLevel};
use tc_moddb::{QueryCfg, StoreId};

use super::Unsupported;
use super::buffs::separate;
use super::gem_property::Grade;
use super::gems::level_of;
use super::instance_mods::{ModSink, Sets, SkillInstance, merge};
use crate::stages::setup::new_mod::NewMod;
use crate::{CalcError, SkillBuff, SkillRef, StageCtx};

/// A skill's mod list in the state, as a [`ModSink`].
pub(super) struct SkillModList<'c, 'a> {
    pub(super) ctx: &'c mut StageCtx<'a>,
    pub(super) skill: SkillRef,
    pub(super) store: StoreId,
}

impl ModSink for SkillModList<'_, '_> {
    fn add(&mut self, modifier: Modifier) -> Result<(), CalcError> {
        self.ctx.add_skill_mod(&self.skill, modifier)
    }

    fn multiplier(&mut self, var: &str) -> Result<f64, CalcError> {
        let names = [ModName::Multiplier(VarId::from_pob(var))];
        let store = self.store;
        self.ctx.query(|world, budget| {
            world.sum(store, ModKind::Base, &QueryCfg::default(), &names, budget)
        })
    }

    fn charge(&mut self, n: usize) -> Result<(), CalcError> {
        self.ctx.charge_iter(n)
    }
}

/// A support the skill takes, at its grade.
#[derive(Clone, Copy, Debug)]
pub(super) struct Taken<'s> {
    pub(super) skill: &'s Skill,
    pub(super) grade: Grade,
}

/// The gem instance an effect comes from, PoB's `srcInstance`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct GemSource {
    pub(super) level: f64,
    pub(super) quality: f64,
    pub(super) corrupted: bool,
    pub(super) corrupt_level: f64,
    pub(super) from_tree: bool,
    pub(super) stage_count: Option<f64>,
}

/// The active effect whose skill the list is for: its stat set index from 0, its level as
/// `validateGemLevel` leaves it, quality, gem and gem instance.
#[derive(Clone, Copy, Debug)]
pub(super) struct Active<'s> {
    pub(super) skill: &'s Skill,
    pub(super) stat_set: Option<usize>,
    pub(super) grade: Grade,
    pub(super) gem: Option<&'s Gem>,
    pub(super) gem_globals: &'s [Modifier],
    pub(super) source: Option<GemSource>,
    /// The level a support-granted skill takes from a skill it supports.
    pub(super) inherited: Option<f64>,
}

/// What every instance of the list is built with besides its skill and grade.
#[derive(Clone, Copy, Debug)]
pub(super) struct Instancing<'s> {
    pub(super) instance: tc_data::Instance,
    pub(super) global: &'s tc_data::StatMap,
}

impl Instancing<'_> {
    fn of<'s>(&'s self, skill: &'s Skill, grade: Grade) -> SkillInstance<'s> {
        let mut instance = self.instance;
        instance.level = grade.level;
        instance.quality = grade.quality;
        SkillInstance {
            skill,
            instance,
            global: self.global,
        }
    }
}

/// Fills the mod list of a skill that is not disabled, querying it with `cfg`, which takes the
/// `GemCorrupted` skill condition of a corrupted gem, and returns the skill's buffs.
pub(super) fn build(
    list: &mut SkillModList<'_, '_>,
    instancing: &Instancing<'_>,
    active: Active<'_>,
    supports: &[Taken<'_>],
    cfg: &mut QueryCfg,
    unsupported: &mut Unsupported,
) -> Result<Vec<SkillBuff>, CalcError> {
    list.charge(supports.len())?;
    for support in supports {
        add_support(list, instancing, support, unsupported)?;
    }
    if active
        .gem
        .is_some_and(|gem| !gem.tags.iter().any(|tag| &**tag == "support"))
        && active.source.is_some()
        && has_list_mod(list, cfg, "SupportedGemProperty")?
    {
        unsupported.add("skills.supported_gem_property");
    }
    add_gem_mods(list, active, cfg)?;
    let extra = extra_skill_stats(list, cfg, unsupported)?;
    let sets = active.stat_set.map_or(Sets::All, Sets::Chosen);
    let of = instancing.of(active.skill, active.grade);
    merge(of, sets, &extra, list, unsupported)?;
    if let Some(level) = level_of(active.skill, active.grade.level) {
        add_level_mods(list, active.skill, level)?;
    }
    for modifier in extra_skill_mods(list, cfg)? {
        list.add(modifier)?;
    }
    if has_list_mod_named(list, "Empowered")?
        && !list_values(list, cfg, "ExtraEmpowerMod")?.is_empty()
    {
        unsupported.add("skills.empower");
    }
    add_stages(list, active, cfg)?;
    separate(list, active.skill, cfg, unsupported)
}

/// For a skill with stages, `Multiplier:<name>MaxStages` above 0, the active stage counts: the
/// gem's chosen count, at least 1 and above `<name>MinimumStage`, capped by the maximum, and
/// one less after the first. `<name>` is the skill's name without white space.
fn add_stages(
    list: &mut SkillModList<'_, '_>,
    active: Active<'_>,
    cfg: &QueryCfg,
) -> Result<(), CalcError> {
    let name: String = (active.skill.name.split(is_lua_space))
        .filter(|part| !part.is_empty())
        .collect();
    let per_projectile = sum_base(list, cfg, "MaxStagesPerAdditionalProjectile")?;
    if per_projectile != 0.0 {
        let count = [ModName::from_pob("ProjectileCount")];
        let store = list.store;
        let more = list
            .ctx
            .query(|world, budget| world.more(store, cfg, &count, budget))?;
        let additional = sum_base(list, cfg, "ProjectileCount")? * more - 1.0;
        let stages = (additional * per_projectile).floor();
        let max = NewMod::new(
            &format!("Multiplier:{name}MaxStages"),
            ModKind::Base,
            stages,
        );
        list.add(max.source("Additional Projectiles").build())?;
    }
    let limit = sum_base(list, cfg, &format!("Multiplier:{name}MaxStages"))?;
    if limit <= 0.0 {
        return Ok(());
    }
    let minimum = sum_base(list, cfg, &format!("Multiplier:{name}MinimumStage"))?;
    let chosen = active.source.and_then(|gem| gem.stage_count).unwrap_or(1.0);
    let count = chosen.max(1.0 + minimum);
    if count > 0.0 {
        for (suffix, value) in [
            ("Stage", limit.min(count)),
            ("StageAfterFirst", (limit - 1.0).min(count - 1.0)),
        ] {
            let stage = NewMod::new(&format!("Multiplier:{name}{suffix}"), ModKind::Base, value);
            list.add(stage.source("Base").build())?;
        }
    }
    Ok(())
}

/// Lua's `%s`: space, tab, line feed, vertical tab, form feed and carriage return.
fn is_lua_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r')
}

/// `Sum("BASE", cfg, name)` over the list and its parents.
fn sum_base(list: &mut SkillModList<'_, '_>, cfg: &QueryCfg, name: &str) -> Result<f64, CalcError> {
    let names = [ModName::from_pob(name)];
    let store = list.store;
    list.ctx
        .query(|world, budget| world.sum(store, ModKind::Base, cfg, &names, budget))
}

/// A taken support's mods: its instance's, then those of its level, and one support count
/// unless it is hidden.
fn add_support(
    list: &mut SkillModList<'_, '_>,
    instancing: &Instancing<'_>,
    support: &Taken<'_>,
    unsupported: &mut Unsupported,
) -> Result<(), CalcError> {
    let skill = support.skill;
    merge(
        instancing.of(skill, support.grade),
        Sets::All,
        &[],
        list,
        unsupported,
    )?;
    let source = format!("Skill:{}", skill.id);
    let Some(level) = level_of(skill, support.grade.level) else {
        unsupported.add("skills.gem_level");
        return Ok(());
    };
    for (name, kind, value) in [
        (
            "SupportManaMultiplier",
            ModKind::More,
            level.mana_multiplier,
        ),
        (
            "ReservationMultiplier",
            ModKind::More,
            level.reservation_multiplier,
        ),
        ("ExtraSpirit", ModKind::Base, level.spirit_reservation_flat),
        ("CooldownRecovery", ModKind::Base, level.cooldown),
    ] {
        if let Some(value) = value {
            list.add(NewMod::new(name, kind, value).source(&source).build())?;
        }
    }
    if !skill.hidden {
        let count = NewMod::new("Multiplier:SupportCount", ModKind::Base, 1.0);
        list.add(count.source("Support Count").build())?;
    }
    if let Some(value) = level.pvp_damage_multiplier {
        let pvp = NewMod::new("PvpDamageMultiplier", ModKind::More, value);
        list.add(pvp.source(&source).build())?;
    }
    Ok(())
}

/// `GemLevel` (the inherited level, source `Inherited Max Level`, if any) and `GemQuality` from
/// the gem instance, else the effect; a corrupted gem's `GemCorruptionLevel` with the
/// `GemCorrupted` skill condition, unless a tree node grants it.
fn add_gem_mods(
    list: &mut SkillModList<'_, '_>,
    active: Active<'_>,
    cfg: &mut QueryCfg,
) -> Result<(), CalcError> {
    let gem = active.source;
    let (level, source) = match active.inherited {
        Some(level) => (level, "Inherited Max Level"),
        None => (gem.map_or(active.grade.level, |gem| gem.level), "Max Level"),
    };
    let max = NewMod::new("GemLevel", ModKind::Base, level).source(source);
    list.add(max.build())?;
    let quality = gem.map_or(active.grade.quality, |gem| gem.quality);
    if !quality.is_nan() {
        let quality = NewMod::new("GemQuality", ModKind::Base, quality).source("Gem Quality");
        list.add(quality.build())?;
    }
    let skill = active.skill;
    if let Some(gem) = gem
        && gem.corrupted
        && !(gem.from_tree || skill.from_item || skill.from_tree)
    {
        let level = NewMod::new("GemCorruptionLevel", ModKind::Base, gem.corrupt_level);
        list.add(level.source("Corruption").build())?;
        cfg.set_skill_condition(VarId::from_pob("GemCorrupted"), true);
    }
    for global in active.gem_globals {
        list.add(global.clone())?;
    }
    Ok(())
}

/// The mods of the active skill's level: `ReservationMultiplier` and `PvpDamageMultiplier`.
fn add_level_mods(
    list: &mut SkillModList<'_, '_>,
    skill: &Skill,
    level: &SkillLevel,
) -> Result<(), CalcError> {
    let source = format!("Skill:{}", skill.id);
    for (name, value) in [
        ("ReservationMultiplier", level.reservation_multiplier),
        ("PvpDamageMultiplier", level.pvp_damage_multiplier),
    ] {
        if let Some(value) = value {
            let more = NewMod::new(name, ModKind::More, value).source(&source);
            list.add(more.build())?;
        }
    }
    Ok(())
}

/// The `ExtraSkillStat` values `{ key, value }` of the list; notes `skills.stat_map` for one
/// that does not read so.
fn extra_skill_stats(
    list: &mut SkillModList<'_, '_>,
    cfg: &QueryCfg,
    unsupported: &mut Unsupported,
) -> Result<Vec<(Box<str>, f64)>, CalcError> {
    let values = list_values(list, cfg, "ExtraSkillStat")?;
    let mut stats = Vec::with_capacity(values.len());
    for value in values {
        let ModValue::Table(table) = value else {
            unsupported.add("skills.stat_map");
            continue;
        };
        let field = |name: &str| table.get(&TableKey::Str(name.into()));
        match (field("key"), field("value")) {
            (Some(ModValue::Str(key)), Some(&ModValue::Number(value))) => {
                stats.push((key.clone(), value));
            }
            _ => unsupported.add("skills.stat_map"),
        }
    }
    Ok(stats)
}

/// The mods the list's `ExtraSkillMod` values hold.
fn extra_skill_mods(
    list: &mut SkillModList<'_, '_>,
    cfg: &QueryCfg,
) -> Result<Vec<Modifier>, CalcError> {
    let values = list_values(list, cfg, "ExtraSkillMod")?;
    Ok(values
        .into_iter()
        .filter_map(|value| match value {
            ModValue::Table(table) => table.nested_mod().cloned(),
            _ => None,
        })
        .collect())
}

/// `List(cfg, name)` over the list and its parents.
fn list_values(
    list: &mut SkillModList<'_, '_>,
    cfg: &QueryCfg,
    name: &str,
) -> Result<Vec<ModValue>, CalcError> {
    store_list_values(list.ctx, list.store, cfg, name)
}

/// `List(cfg, name)` over the store `store` and its parents.
pub(super) fn store_list_values(
    ctx: &mut StageCtx<'_>,
    store: StoreId,
    cfg: &QueryCfg,
    name: &str,
) -> Result<Vec<ModValue>, CalcError> {
    let names = [ModName::from_pob(name)];
    ctx.query(|world, budget| {
        let values = world.list(store, cfg, &names, budget)?;
        Ok(values
            .into_iter()
            .map(std::borrow::Cow::into_owned)
            .collect())
    })
}

/// Whether the list or its parents hold a `LIST` mod `name` that `cfg` matches.
fn has_list_mod(
    list: &mut SkillModList<'_, '_>,
    cfg: &QueryCfg,
    name: &str,
) -> Result<bool, CalcError> {
    let names = [ModName::from_pob(name)];
    let store = list.store;
    list.ctx
        .query(|world, budget| world.has_mod(store, ModKind::List, cfg, &names, budget))
}

/// Whether the list itself holds a mod `name`, whatever its type and tags.
fn has_list_mod_named(list: &mut SkillModList<'_, '_>, name: &str) -> Result<bool, CalcError> {
    let name = ModName::from_pob(name);
    let mods = list.ctx.state().skill_mods(&list.skill)?;
    let found = mods.iter().any(|m| m.name == name);
    list.charge(mods.len())?;
    Ok(found)
}

//! Builds each active skill of the skill setup: `createActiveSkill`, then the weapon checks,
//! the stat-map skill flags, the mod and keyword flags and the `DisableSkill` check of
//! `buildActiveSkillModList` (design note 0013 §3).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1161, 2186-2217,
// 2563-2584); src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList (lines 507-591,
// 699-754) @ 868135ae. The engine equips no items yet, so both weapon slots are empty and no
// skill is a minion's; `skillDist`, `slotName` and `skillPart` are left out of the skill cfg,
// whose only reader here is the `DisableSkill` check.
// Behaviour reference: src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList
// (line 553) @ 60e8e7c4, for the weapon types a skill that requires a shield ignores, and
// (lines 533, 568-575, 595, 613-625, 891-902, 969-976) @ 60e8e7c4, for the concoctions' own
// attack time, the stat map's fake hit ailments, the level's attack times and the Hollow Palm
// Technique damage the engine does not add.

use tc_core::budget::Counter;
use tc_core::model::{ModFlags, ModKind, ModName, ModValue, Modifier, VarId};
use tc_data::{AltQuality, GameData, Gem, Instance, Skill};
use tc_moddb::{QueryCfg, SkillCfg, StoreId};

use super::Unsupported;
use super::construct::create;
use super::flags::{Hand, Weapon, mod_flags, weapon_flags};
use super::gem_property::Grade;
use super::gems::{level_of, valid_level};
use super::mod_list::{self, Active, GemSource, Instancing, SkillModList, Taken};
use super::supports::has_type;
use crate::stages::setup::tables::{GAME, Tables};
use crate::{
    ActiveSkill, ActorRef, CalcError, DisableReason, SkillBuff, SkillFlags, SkillId, StageCtx,
};
use std::collections::BTreeMap;

/// PoB's `SkillType.RequiresShield`, `SkillType.Grenade`, `SkillType.DualWieldOnly` and
/// `SkillType.Attack`. `MainHandOnly` and `DualWieldRequiresDifferentTypes` are not skill
/// types at the pin, so PoB's tests of them never hold.
const REQUIRES_SHIELD: f64 = 10.0;
const GRENADE: f64 = 159.0;
const DUAL_WIELD_ONLY: f64 = 4.0;
const ATTACK: f64 = 1.0;

/// What every active skill of the player is built with.
#[derive(Debug)]
pub(super) struct Builder<'d> {
    data: &'d GameData,
    actor: ActorRef,
    store: StoreId,
    hands: [Weapon<'d>; 2],
    hollow_palm: bool,
    grenades_use_main_hand: bool,
    alt_quality: AltQuality,
    base_effectiveness: f64,
}

/// An active effect to build: its skill, stat set index, level, quality, gem and gem instance.
#[derive(Clone, Copy, Debug)]
pub(super) struct Effect<'s> {
    pub(super) skill: &'s Skill,
    pub(super) stat_set: f64,
    pub(super) grade: Grade,
    pub(super) gem: Option<&'s Gem>,
    pub(super) gem_globals: &'s [Modifier],
    pub(super) source: Option<GemSource>,
    /// The level a support-granted skill takes from a skill it supports.
    pub(super) inherited: Option<f64>,
}

impl<'d> Builder<'d> {
    /// The player's weapon data with no items equipped: the class's unarmed weapon in the main
    /// hand and nothing in the off hand, unless Hollow Palm Technique puts the unarmed weapon in
    /// both, each attacking as though with a staff, and sets the `HollowPalm` condition;
    /// `CanAttackAsOneHandMaceUnarmed` adds a one-handed mace to the main hand's.
    pub(super) fn new(
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        data: &'d GameData,
        class: u32,
        unsupported: &mut Unsupported,
    ) -> Result<Self, CalcError> {
        let store = ctx.state().mod_db(actor)?;
        let unarmed = || {
            let weapon = data.unarmed_weapon(class)?;
            let name = &*weapon.weapon_type;
            Some(Weapon {
                info: data.weapon_type(name).map(|info| (name, info)),
                ..Weapon::default()
            })
        };
        let mut main = unarmed().ok_or(CalcError::MissingData {
            table: "unarmedWeaponData",
            key: "classId",
        })?;
        let mut off = Weapon::default();
        let hollow_palm = has_keystone(ctx, store, "Hollow Palm Technique")?;
        if hollow_palm {
            off = main.clone();
            for hand in [&mut main, &mut off] {
                hand.as_though.push(data.quarterstaff_type());
            }
            ctx.set_condition(actor, VarId::from_pob("HollowPalm"), true)?;
        }
        if flag(ctx, store, "CanAttackAsOneHandMaceUnarmed")? {
            main.as_though.push("One Hand Mace");
        }
        if flag(ctx, store, "UseFacebreakerItemDamage")? {
            unsupported.add("skills.facebreaker_damage");
        }
        let grenades_use_main_hand = flag(ctx, store, "GrenadesUseMainHandMartialWeapon")?
            || trarthan_ingenuity(ctx, store, data)?;
        let alt_quality = ctx.state().alt_quality();
        let base_effectiveness =
            Tables::new(data).constant(GAME, "SkillDamageBaseEffectiveness")?;
        Ok(Self {
            data,
            actor,
            store,
            hands: [main, off],
            hollow_palm,
            grenades_use_main_hand,
            alt_quality,
            base_effectiveness,
        })
    }

    /// PoB's default main skill: `MeleeUnarmedPlayer` at level 1, quality 0, with no supports.
    pub(super) fn default_skill(
        &self,
        ctx: &mut StageCtx<'_>,
        unsupported: &mut Unsupported,
    ) -> Result<ActiveSkill, CalcError> {
        let skill = self
            .data
            .skill("MeleeUnarmedPlayer")
            .map_err(CalcError::SkillData)?
            .ok_or(CalcError::MissingData {
                table: "skills",
                key: "MeleeUnarmedPlayer",
            })?;
        let effect = Effect {
            skill: &skill,
            stat_set: 1.0,
            grade: Grade {
                level: 1.0,
                quality: 0.0,
            },
            gem: None,
            gem_globals: &[],
            source: None,
            inherited: None,
        };
        self.build(ctx, effect, &[], unsupported)
    }

    /// The active skill of `effect` with its group's applied supports `supports`, and its
    /// skill mod list.
    pub(super) fn build(
        &self,
        ctx: &mut StageCtx<'_>,
        effect: Effect<'_>,
        supports: &[Taken<'_>],
        unsupported: &mut Unsupported,
    ) -> Result<ActiveSkill, CalcError> {
        let skill = effect.skill;
        let stat_set_at = stat_set_index(effect.stat_set);
        let stat_set = stat_set_at.and_then(|at| skill.stat_sets.get(at));
        let support_skills: Vec<&Skill> = supports.iter().map(|taken| taken.skill).collect();
        let created = create(skill, stat_set, &support_skills);
        let (types, mut flags) = (created.types, created.flags);
        let mut disabled = None;
        if has_type(&types, REQUIRES_SHIELD) || flags.contains("shieldAttack") {
            disabled = Some(DisableReason::RequiresShield);
        }
        let taken: Vec<Taken<'_>> = created
            .supports
            .iter()
            .filter_map(|&at| supports.get(at).copied())
            .collect();
        let taken_skills: Vec<&Skill> = taken.iter().map(|taken| taken.skill).collect();
        let stats = stat_set.map_or_else(BTreeMap::new, |set| {
            self.instance_stats(skill, set, effect.grade, unsupported)
        });
        let usage = Usage {
            skill,
            types: &types,
            supports: &taken_skills,
            concoction: concoction_attack_time(&stats),
        };
        let (weapon, unarmed_attack_time) =
            self.weapons(usage, &mut flags, &mut disabled, unsupported);
        let fake_hit_ailment = (self.stat_map_flags(skill, &stats, &mut flags, unsupported))
            .or(created.fake_hit_ailment);
        let weapon1 = flags.contains("weapon1Attack").then_some(weapon[0]);
        let (mods, keywords) = mod_flags(&mut flags, &types, weapon1);
        if flags.contains("totem") {
            unsupported.add("skills.totem_base");
        }
        let mut cfg = QueryCfg::default();
        cfg.flags = mods | weapon[0];
        cfg.keyword_flags = Some(keywords);
        cfg.skill = self.skill_cfg(skill, &types, effect.gem)?;
        if self.disabled_by_mods(ctx, &cfg)? {
            disabled = Some(DisableReason::Disabled);
        }
        if disabled.is_some() {
            flags = SkillFlags::default();
            flags.set("disable");
        }
        let mod_list = ctx.add_skill(self.actor, SkillId::new(&skill.id)?)?;
        let mut buffs = Vec::new();
        let mut level = None;
        if disabled.is_none() {
            let list = SkillModList {
                store: ctx.state().skill(&mod_list)?.mod_list(),
                ctx,
                skill: mod_list.clone(),
            };
            let active = (effect, stat_set_at);
            let filled = self.fill_mod_list(list, active, &taken, &mut cfg, unsupported)?;
            buffs = filled.0;
            level = level_of(skill, filled.1);
        }
        Ok(ActiveSkill {
            id: skill.id.clone(),
            types: types.into_boxed_slice(),
            flags,
            supports: created.supports.into_boxed_slice(),
            weapon_flags: weapon,
            mod_flags: mods,
            keyword_flags: keywords,
            disabled,
            mod_list,
            buffs: buffs.into_boxed_slice(),
            fake_hit_ailment,
            attack_time: level.and_then(|l| l.attack_time).or(unarmed_attack_time),
            additional_attack_time: level.and_then(|l| l.additional_attack_time),
        })
    }

    fn instance_stats<'s>(
        &self,
        skill: &'s Skill,
        stat_set: &'s tc_data::StatSet,
        grade: Grade,
        unsupported: &mut Unsupported,
    ) -> BTreeMap<&'s str, f64> {
        let mut instance = self.instancing().instance;
        instance.level = grade.level;
        instance.quality = grade.quality;
        skill
            .instance_stats(stat_set, instance)
            .unwrap_or_else(|_| {
                unsupported.add("skills.instance_stats");
                BTreeMap::new()
            })
    }

    fn stat_map_flags(
        &self,
        skill: &Skill,
        stats: &BTreeMap<&str, f64>,
        flags: &mut SkillFlags,
        unsupported: &mut Unsupported,
    ) -> Option<Box<str>> {
        let global = self.data.skill_stat_map();
        let mut from_stats: Option<&str> = None;
        for (stat, _) in stats.iter().filter(|(_, value)| **value != 0.0) {
            let Some(mapping) = skill.stat_map.get(stat).or_else(|| global.get(stat)) else {
                continue;
            };
            if let Some(flag) = mapping.skill_flag.as_deref() {
                flags.set(flag);
            }
            if let Some(ailment) = mapping.fake_hit_ailment.as_deref() {
                if from_stats.is_some_and(|held| held != ailment) {
                    unsupported.add("skills.stat_map");
                }
                from_stats = Some(ailment);
                flags.set("fakeHit");
            }
        }
        from_stats.map(Box::from)
    }

    /// `Flag(skillCfg, "DisableSkill") and not Flag(skillCfg, "EnableSkill")` on the actor's
    /// ModDb.
    fn disabled_by_mods(&self, ctx: &mut StageCtx<'_>, cfg: &QueryCfg) -> Result<bool, CalcError> {
        let names = |name| [ModName::from_pob(name)];
        let store = self.store;
        ctx.query(|world, budget| {
            Ok(world.flag(store, cfg, &names("DisableSkill"), budget)?
                && !world.flag(store, cfg, &names("EnableSkill"), budget)?)
        })
    }

    /// Fills the mod list of the skill of `effect`, with its stat set index from 0, which takes
    /// the supports `taken`, and returns the skill's buffs.
    fn fill_mod_list(
        &self,
        mut list: SkillModList<'_, '_>,
        (effect, stat_set): (Effect<'_>, Option<usize>),
        taken: &[Taken<'_>],
        cfg: &mut QueryCfg,
        unsupported: &mut Unsupported,
    ) -> Result<(Vec<SkillBuff>, f64), CalcError> {
        let skill = effect.skill;
        let level = valid_level(skill, effect.gem, effect.grade.level).unwrap_or_else(|| {
            unsupported.add("skills.gem_level");
            effect.grade.level
        });
        let active = Active {
            skill,
            stat_set,
            grade: Grade {
                level,
                quality: effect.grade.quality,
            },
            gem: effect.gem,
            gem_globals: effect.gem_globals,
            source: effect.source,
            inherited: effect.inherited,
        };
        let instancing = self.instancing();
        let buffs = mod_list::build(&mut list, &instancing, active, taken, cfg, unsupported)?;
        if self.hollow_palm {
            let quarterstaff = self.data.quarterstaff_type();
            let names = [ModName::from_pob("UseHollowPalmDamage")];
            let store = list.store;
            if skill.weapon_types.iter().any(|t| &**t == quarterstaff)
                || list
                    .ctx
                    .query(|world, budget| world.flag(store, cfg, &names, budget))?
            {
                unsupported.add("skills.hollow_palm_damage");
            }
        }
        Ok((buffs, level))
    }

    /// What the skill instances of the player are built with.
    fn instancing(&self) -> Instancing<'d> {
        Instancing {
            instance: Instance {
                level: 1.0,
                quality: 0.0,
                actor_level: None,
                alt_quality: self.alt_quality,
                base_effectiveness: self.base_effectiveness,
            },
            global: self.data.skill_stat_map(),
        }
    }

    /// Both hands' attack flags, setting `weapon1Attack`, `weapon2Attack` and
    /// `bothWeaponAttack`, pruning `melee` or `projectile` by the main hand's weapon, and
    /// disabling the skill when a hand it needs cannot be used.
    fn weapons(
        &self,
        usage: Usage<'_>,
        flags: &mut SkillFlags,
        disabled: &mut Option<DisableReason>,
        unsupported: &mut Unsupported,
    ) -> ([ModFlags; 2], Option<f64>) {
        let mut weapon = [ModFlags::empty(); 2];
        let mut attack_time = None;
        if flags.contains("shieldAttack") {
            flags.set("weapon2Attack");
            return (weapon, attack_time);
        }
        let main_hand_martial = self.grenades_use_main_hand
            && has_type(usage.types, GRENADE)
            && has_type(usage.types, ATTACK);
        let own_types = !main_hand_martial && !has_type(usage.types, REQUIRES_SHIELD);
        let lists = weapon_lists(usage.skill, usage.supports, own_types);
        let mut hand = |weapon: &Weapon<'d>| {
            weapon_flags(weapon, &lists).unwrap_or_else(|_| {
                unsupported.add("skills.weapon_flag");
                Hand::Empty
            })
        };
        let attacks = flags.contains("attack") || flags.contains("dotFromAttack");
        let unarmed = flags.contains("unarmed");
        let own = |hand_flags| {
            if unarmed {
                ModFlags::UNARMED
            } else {
                hand_flags
            }
        };
        let (main, off) = (hand(&self.hands[0]), hand(&self.hands[1]));
        let mut main_attack = false;
        match main {
            Hand::Usable(hand_flags, info) if !main_hand_martial => {
                if attacks {
                    if hand_flags == ModFlags::UNARMED
                        && let Some(time) = usage.concoction
                    {
                        flags.set("replaceUnarmed");
                        attack_time = Some(time);
                    } else {
                        weapon[0] = own(hand_flags);
                    }
                    main_attack = true;
                    if info.melee && flags.contains("melee") {
                        flags.unset("projectile");
                    } else if !info.melee && flags.contains("projectile") {
                        flags.unset("melee");
                    }
                }
            }
            Hand::Usable(..) | Hand::Unusable(_) => *disabled = Some(DisableReason::MainHand),
            Hand::Empty => {
                if main_hand_martial
                    || has_type(usage.types, DUAL_WIELD_ONLY)
                    || flags.contains("forceMainHand")
                {
                    *disabled = Some(DisableReason::MainHand);
                }
            }
        }
        let mut off_attack = false;
        if !main_hand_martial && !flags.contains("forceMainHand") {
            match off {
                Hand::Usable(hand_flags, _) => {
                    if attacks && !flags.contains("replaceUnarmed") {
                        weapon[1] = own(hand_flags);
                        off_attack = true;
                    }
                }
                Hand::Unusable(_) => {
                    disabled.get_or_insert(DisableReason::OffHand);
                }
                Hand::Empty if has_type(usage.types, DUAL_WIELD_ONLY) => {
                    disabled.get_or_insert(DisableReason::OffHand);
                }
                // A disabled skill already has a reason, so "No usable weapon equipped" never
                // replaces it.
                Hand::Empty => {}
            }
        }
        set_attack_flags(flags, main_attack, off_attack);
        (weapon, attack_time)
    }

    /// The skill part of the skill cfg: the name without a leading `Vaal `, the id, the types
    /// and the gem.
    fn skill_cfg(
        &self,
        skill: &Skill,
        types: &[tc_core::model::SkillTypeId],
        gem: Option<&Gem>,
    ) -> Result<SkillCfg, CalcError> {
        let mut cfg = SkillCfg::default();
        cfg.name = Some(
            skill
                .name
                .strip_prefix("Vaal ")
                .unwrap_or(&skill.name)
                .into(),
        );
        cfg.id = Some(skill.id.clone());
        cfg.types = types.iter().copied().collect();
        cfg.gem = gem
            .map(|gem| crate::active_skill::gem_cfg(self.data, gem, skill))
            .transpose()?;
        Ok(cfg)
    }
}

/// The weapon type lists the hands are checked against: the skill's, unless a grenade uses the
/// main hand's martial weapon, then each taken support's, leaving out those that list none.
fn weapon_lists<'s>(
    skill: &'s Skill,
    supports: &[&'s Skill],
    own_types: bool,
) -> Vec<&'s [Box<str>]> {
    let own = own_types.then_some(&*skill.weapon_types);
    let theirs = supports.iter().map(|support| &*support.weapon_types);
    own.into_iter()
        .chain(theirs)
        .filter(|list| !list.is_empty())
        .collect()
}

#[derive(Clone, Copy, Debug)]
struct Usage<'s> {
    skill: &'s Skill,
    types: &'s [tc_core::model::SkillTypeId],
    supports: &'s [&'s Skill],
    concoction: Option<f64>,
}

fn set_attack_flags(flags: &mut SkillFlags, main_attack: bool, off_attack: bool) {
    for (attacks, name) in [
        (main_attack, "weapon1Attack"),
        (off_attack, "weapon2Attack"),
    ] {
        if attacks {
            flags.set(name);
        }
    }
    if flags.contains("attack") && main_attack && off_attack {
        flags.set("bothWeaponAttack");
    }
}

fn concoction_attack_time(stats: &BTreeMap<&str, f64>) -> Option<f64> {
    let replaces =
        stats.get("replace_main_hand_unarmed_attack_stats_with_nothing_type") == Some(&1.0);
    let time = stats
        .get("main_hand_base_weapon_attack_duration_ms")
        .copied();
    time.filter(|&time| replaces && time > 0.0)
}

/// The positions in `supports` of those that `skill`, with stat set `stat_set`, takes, as
/// [`create`] chooses them.
pub(super) fn taken_supports(skill: &Skill, stat_set: f64, supports: &[Taken<'_>]) -> Vec<usize> {
    let stat_set = stat_set_index(stat_set).and_then(|at| skill.stat_sets.get(at));
    let skills: Vec<&Skill> = supports.iter().map(|taken| taken.skill).collect();
    create(skill, stat_set, &skills).supports
}

/// `statSets[index]`: an integer index from 1.
fn stat_set_index(index: f64) -> Option<usize> {
    if index.fract() != 0.0 || !(1.0..=4_294_967_295.0).contains(&index) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "index is an integer in [1, u32::MAX], checked above, so the cast is exact"
    )]
    let index = index as u32;
    usize::try_from(index - 1).ok()
}

/// `modDB:Flag(nil, name)`.
fn flag(ctx: &mut StageCtx<'_>, store: StoreId, name: &str) -> Result<bool, CalcError> {
    let names = [ModName::from_pob(name)];
    ctx.query(|world, budget| world.flag(store, &QueryCfg::default(), &names, budget))
}

/// Whether the raw `Keystone` mods of the ModDb, PoB's `modDB.mods.Keystone`, hold `name`,
/// whatever their tags.
fn has_keystone(ctx: &mut StageCtx<'_>, store: StoreId, name: &str) -> Result<bool, CalcError> {
    let keystone = ModName::from_pob("Keystone");
    ctx.query(|world, budget| {
        for (bucket_name, bucket) in world.buckets(store)? {
            budget.charge_iter(Counter::ModEvals, 1)?;
            if bucket_name != &keystone {
                continue;
            }
            for modifier in bucket {
                budget.charge_iter(Counter::ModEvals, 1)?;
                if matches!(&modifier.value, ModValue::Str(value) if &**value == name) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    })
}

/// Whether the player has the Trarthan Ingenuity keystone (`modDB:List(nil, "Keystone")` holds
/// its name) and the keystone's own mods flag `GrenadesUseMainHandMartialWeapon`.
fn trarthan_ingenuity(
    ctx: &mut StageCtx<'_>,
    store: StoreId,
    data: &GameData,
) -> Result<bool, CalcError> {
    const NAME: &str = "Trarthan Ingenuity";
    let Some(node) = data.nodes().iter().find(|node| &*node.name == NAME) else {
        return Ok(false);
    };
    let flag = ModName::from_pob("GrenadesUseMainHandMartialWeapon");
    let flags_it = node
        .mods
        .iter()
        .any(|m| m.name == flag && m.kind == ModKind::Flag && m.value == ModValue::Bool(true));
    if !flags_it {
        return Ok(false);
    }
    let names = [ModName::from_pob("Keystone")];
    let listed = ctx.query(|world, budget| {
        let list = world.list(store, &QueryCfg::default(), &names, budget)?;
        Ok(list
            .iter()
            .any(|value| matches!(&**value, ModValue::Str(v) if &**v == NAME)))
    })?;
    Ok(listed)
}

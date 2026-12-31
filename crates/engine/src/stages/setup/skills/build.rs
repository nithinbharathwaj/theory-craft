//! Builds each active skill of the skill setup: `createActiveSkill`, then the weapon checks,
//! the stat-map skill flags, the mod and keyword flags and the `DisableSkill` check of
//! `buildActiveSkillModList` (design note 0013 §3).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1161, 2186-2217,
// 2563-2584); src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList (lines 507-591,
// 699-754), calcs.createMinionSkills (lines 1196-1197) @ 868135ae. The engine equips no items
// yet, so the player's weapon slots are empty; `skillDist`, `slotName` and `skillPart` are left
// out of the skill cfg, whose only reader here is the `DisableSkill` check.

use tc_core::budget::Counter;
use tc_core::model::{ModFlags, ModKind, ModName, ModValue, Modifier, VarId};
use tc_data::{AltQuality, GameData, Gem, Instance, Skill};
use tc_moddb::{QueryCfg, SkillCfg, StoreId};

use super::Unsupported;
use super::buffs::separate;
use super::construct::create;
use super::flags::{Hand, Weapon, mod_flags, weapon_flags};
use super::gem_property::Grade;
use super::gems::{MinionChoice, valid_level};
use super::minion::{self, Minions, Summoner};
use super::mod_list::{self, Active, GemSource, Instancing, SkillModList, Taken};
use super::supports::{SummonerTypes, has_type};
use crate::stages::setup::tables::{GAME, Tables};
use crate::{
    ActiveSkill, ActorRef, CalcError, DisableReason, MinionSpec, SkillBuff, SkillFlags, SkillId,
    StageCtx,
};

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
    hands: [Weapon<'d>; 2],
    grenades_use_main_hand: bool,
    alt_quality: AltQuality,
    base_effectiveness: f64,
    minions: Option<Minions<'d>>,
}

/// An active effect to build: its skill, stat set index, level, quality, gem, gem instance and
/// the gem's saved minion choices.
#[derive(Clone, Copy, Debug)]
pub(super) struct Effect<'s> {
    pub(super) skill: &'s Skill,
    pub(super) stat_set: f64,
    pub(super) grade: Grade,
    pub(super) gem: Option<&'s Gem>,
    pub(super) gem_globals: &'s [Modifier],
    pub(super) source: Option<GemSource>,
    pub(super) minion: Option<&'s MinionChoice>,
    pub(super) summon: Option<Summon<'s>>,
}

/// What a minion skill takes from the skill that summoned its minion, PoB's `summonSkill`: that
/// skill's name and types, the mods of the minion's data and the minion's level, its actor level.
#[derive(Clone, Copy, Debug)]
pub(super) struct Summon<'s> {
    pub(super) name: &'s str,
    pub(super) types: SummonerTypes<'s>,
    pub(super) skill_mods: &'s [Modifier],
    pub(super) actor_level: f64,
}

impl<'d> Builder<'d> {
    /// The player's weapon data with no items equipped: the class's unarmed weapon in the main
    /// hand and nothing in the off hand, unless Hollow Palm Technique puts the unarmed weapon in
    /// both, each attacking as though with a staff, and sets the `HollowPalm` condition;
    /// `CanAttackAsOneHandMaceUnarmed` adds a one-handed mace to the main hand's. Skills'
    /// minions are created with `minions`.
    pub(super) fn new(
        ctx: &mut StageCtx<'_>,
        (actor, class): (ActorRef, u32),
        (data, minions): (&'d GameData, Minions<'d>),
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
        if has_keystone(ctx, store, "Hollow Palm Technique")? {
            off = main.clone();
            for hand in [&mut main, &mut off] {
                hand.as_though.push("Staff");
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
            hands: [main, off],
            grenades_use_main_hand,
            alt_quality,
            base_effectiveness,
            minions: Some(minions),
        })
    }

    /// The builder of the skills of a minion, the actor `actor`, with a weapon of type
    /// `weapon_type` in the main hand and nothing in the off hand. Its skills create no minion.
    pub(super) fn minion(
        ctx: &StageCtx<'_>,
        actor: ActorRef,
        data: &'d GameData,
        weapon_type: &str,
    ) -> Result<Self, CalcError> {
        let main = Weapon {
            info: data
                .weapon_type(weapon_type)
                .map(|info| (&*info.name, info)),
            ..Weapon::default()
        };
        Ok(Self {
            data,
            actor,
            hands: [main, Weapon::default()],
            grenades_use_main_hand: false,
            alt_quality: ctx.state().alt_quality(),
            base_effectiveness: Tables::new(data).constant(GAME, "SkillDamageBaseEffectiveness")?,
            minions: None,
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
            minion: None,
            summon: None,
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
        let summon = effect.summon;
        let created = create(skill, stat_set, &support_skills, summon.map(|s| s.types));
        let (types, mut flags) = (created.types, created.flags);
        let mut disabled = None;
        if (has_type(&types, REQUIRES_SHIELD) || flags.contains("shieldAttack")) && summon.is_none()
        {
            disabled = Some(DisableReason::RequiresShield);
        }
        let taken: Vec<Taken<'_>> = created
            .supports
            .iter()
            .filter_map(|&at| supports.get(at).copied())
            .collect();
        let taken_skills: Vec<&Skill> = taken.iter().map(|taken| taken.skill).collect();
        let weapon = self.weapons(
            skill,
            &types,
            &taken_skills,
            &mut flags,
            &mut disabled,
            unsupported,
        );
        if let Some(stat_set) = stat_set {
            self.stat_map_flags(skill, stat_set, effect.grade, &mut flags, unsupported);
        }
        let weapon1 = flags.contains("weapon1Attack").then_some(weapon[0]);
        let (mods, keywords) = mod_flags(&mut flags, &types, weapon1);
        if flags.contains("totem") {
            unsupported.add("skills.totem_base");
        }
        let mut cfg = QueryCfg::default();
        cfg.flags = mods | weapon[0];
        cfg.keyword_flags = Some(keywords);
        cfg.skill = self.skill_cfg(skill, &types, effect.gem)?;
        cfg.skill.summon_name = summon.map(|summon| summon.name.into());
        let mod_list = ctx.add_skill(self.actor, SkillId::new(&skill.id)?)?;
        let store = ctx.state().skill(&mod_list)?.mod_list();
        let skill_mods = summon.map_or(&[][..], |summon| summon.skill_mods);
        ctx.charge_iter(skill_mods.len())?;
        for modifier in skill_mods {
            ctx.add_skill_mod(&mod_list, modifier.clone())?;
        }
        if Self::disabled_by_mods(ctx, store, &cfg)? {
            disabled = Some(DisableReason::Disabled);
        }
        if disabled.is_some() {
            flags = SkillFlags::default();
            flags.set("disable");
        }
        let (mut buffs, mut minion) = (Vec::new(), None);
        if disabled.is_none() {
            let list = SkillModList {
                store,
                ctx,
                skill: mod_list.clone(),
            };
            let active = (effect, stat_set_at);
            (buffs, minion) = self.fill_mod_list(list, active, &taken, &mut cfg, unsupported)?;
        }
        if minion.is_some() {
            flags.set("haveMinion");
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
            minion,
        })
    }

    /// Sets the skill flags of the stats of `stat_set` at `grade` whose stat map entry names one
    /// and that are not zero.
    fn stat_map_flags(
        &self,
        skill: &Skill,
        stat_set: &tc_data::StatSet,
        grade: Grade,
        flags: &mut SkillFlags,
        unsupported: &mut Unsupported,
    ) {
        let mut instance = self.instancing().instance;
        instance.level = grade.level;
        instance.quality = grade.quality;
        let Ok(stats) = skill.instance_stats(stat_set, instance) else {
            unsupported.add("skills.instance_stats");
            return;
        };
        for (stat, value) in stats {
            let mapped = skill
                .stat_map
                .get(stat)
                .and_then(|m| m.skill_flag.as_deref());
            if let Some(flag) = mapped.filter(|_| value != 0.0) {
                flags.set(flag);
            }
        }
    }

    /// `Flag(skillCfg, "DisableSkill") and not Flag(skillCfg, "EnableSkill")` on the skill's
    /// mod list `store` and its parents.
    fn disabled_by_mods(
        ctx: &mut StageCtx<'_>,
        store: StoreId,
        cfg: &QueryCfg,
    ) -> Result<bool, CalcError> {
        let names = |name| [ModName::from_pob(name)];
        ctx.query(|world, budget| {
            Ok(world.flag(store, cfg, &names("DisableSkill"), budget)?
                && !world.flag(store, cfg, &names("EnableSkill"), budget)?)
        })
    }

    /// Fills the mod list of the skill of `effect`, with its stat set index from 0, which takes
    /// the supports `taken`, and returns the skill's buffs and minion.
    fn fill_mod_list(
        &self,
        mut list: SkillModList<'_, '_>,
        (effect, stat_set): (Effect<'_>, Option<usize>),
        taken: &[Taken<'_>],
        cfg: &mut QueryCfg,
        unsupported: &mut Unsupported,
    ) -> Result<(Vec<SkillBuff>, Option<MinionSpec>), CalcError> {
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
            actor_level: effect.summon.map(|summon| summon.actor_level),
        };
        let instancing = self.instancing();
        mod_list::build(&mut list, &instancing, active, taken, cfg, unsupported)?;
        let summoner = Summoner {
            skill,
            level,
            choice: effect.minion,
        };
        let minion = match &self.minions {
            Some(minions) => {
                minion::create(&mut list, cfg, &summoner, (self.data, minions), unsupported)?
            }
            None => None,
        };
        let buffs = separate(&mut list, skill, cfg, unsupported)?;
        Ok((buffs, minion))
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
        skill: &Skill,
        types: &[tc_core::model::SkillTypeId],
        supports: &[&Skill],
        flags: &mut SkillFlags,
        disabled: &mut Option<DisableReason>,
        unsupported: &mut Unsupported,
    ) -> [ModFlags; 2] {
        let summoned = self.minions.is_none();
        let mut weapon = [ModFlags::empty(); 2];
        if flags.contains("shieldAttack") {
            flags.set("weapon2Attack");
            return weapon;
        }
        let main_hand_martial =
            self.grenades_use_main_hand && has_type(types, GRENADE) && has_type(types, ATTACK);
        let lists = weapon_lists(skill, supports, main_hand_martial);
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
        let (mut main, off) = (hand(&self.hands[0]), hand(&self.hands[1]));
        if summoned && !matches!(main, Hand::Usable(..)) {
            main = self.no_weapon(unsupported);
        }
        let mut main_attack = false;
        match main {
            Hand::Usable(hand_flags, info) if !main_hand_martial => {
                if attacks {
                    weapon[0] = own(hand_flags);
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
                if !summoned
                    && (main_hand_martial
                        || has_type(types, DUAL_WIELD_ONLY)
                        || flags.contains("forceMainHand"))
                {
                    *disabled = Some(DisableReason::MainHand);
                }
            }
        }
        let mut off_attack = false;
        if !main_hand_martial && !flags.contains("forceMainHand") {
            match off {
                Hand::Usable(hand_flags, _) => {
                    if attacks {
                        weapon[1] = own(hand_flags);
                        off_attack = true;
                    }
                }
                Hand::Unusable(_) if !summoned => {
                    disabled.get_or_insert(DisableReason::OffHand);
                }
                Hand::Empty if has_type(types, DUAL_WIELD_ONLY) && !summoned => {
                    disabled.get_or_insert(DisableReason::OffHand);
                }
                // A disabled skill already has a reason, so "No usable weapon equipped" never
                // replaces it.
                Hand::Unusable(_) | Hand::Empty => {}
            }
        }
        if main_attack {
            flags.set("weapon1Attack");
        }
        if off_attack {
            flags.set("weapon2Attack");
        }
        if flags.contains("attack") && main_attack && off_attack {
            flags.set("bothWeaponAttack");
        }
        weapon
    }

    /// What a minion skill attacks with when its weapon is not usable: the `None` weapon type,
    /// without the weapon flags.
    fn no_weapon(&self, unsupported: &mut Unsupported) -> Hand<'d> {
        let Some(info) = self.data.weapon_type("None") else {
            return Hand::Empty;
        };
        match ModFlags::from_name(&info.flag.to_ascii_uppercase()) {
            Some(flags) => Hand::Usable(flags, info),
            None => {
                unsupported.add("skills.weapon_flag");
                Hand::Empty
            }
        }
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
    martial: bool,
) -> Vec<&'s [Box<str>]> {
    let own = (!martial).then_some(&*skill.weapon_types);
    let theirs = supports.iter().map(|support| &*support.weapon_types);
    own.into_iter()
        .chain(theirs)
        .filter(|list| !list.is_empty())
        .collect()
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

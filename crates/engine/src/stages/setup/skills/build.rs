//! Builds each active skill of the skill setup: `createActiveSkill`, then the weapon checks,
//! the stat-map skill flags, the mod and keyword flags and the `DisableSkill` check of
//! `buildActiveSkillModList` (design note 0013 §3).

// Behaviour reference: src/Modules/CalcSetup.lua calcs.initEnv (lines 1161, 2563-2584);
// src/Modules/CalcActiveSkill.lua calcs.buildActiveSkillModList (lines 507-591, 699-754)
// @ 868135ae. No skill is a minion's; `slotName` and `skillPart` are left out of the skill cfg.

use tc_core::budget::Counter;
use tc_core::model::{KeywordFlags, ModFlags, ModKind, ModName, ModValue, Modifier, VarId};
use tc_data::{AltQuality, GameData, Gem, Instance, Skill};
use tc_moddb::{QueryCfg, SkillCfg, StoreId};

use super::Unsupported;
use super::construct::create;
use super::flags::{Hand, Weapon, mod_flags, weapon_flags};
use super::gem_property::Grade;
use super::gems::{level_of, valid_level};
use super::mod_list::{
    self, Active, GemSource, Instancing, SkillModList, Taken, store_list_values,
};
use super::skill_data;
use super::supports::has_type;
use super::totem;
use super::weapons::Hands;
use crate::skill_reservation::ReservationInputs;
use crate::stages::setup::tables::{GAME, Tables};
use crate::{
    ActiveSkill, ActorRef, CalcError, DisableReason, SkillBuff, SkillCalc, SkillData, SkillFlags,
    SkillId, SkillRef, StageCtx,
};

/// PoB's `SkillType.RequiresShield`, `SkillType.Grenade`, `SkillType.DualWieldOnly` and
/// `SkillType.Attack`. `MainHandOnly` and `DualWieldRequiresDifferentTypes` are not skill
/// types at the pin, so PoB's tests of them never hold.
const REQUIRES_SHIELD: f64 = 10.0;
const GRENADE: f64 = 159.0;
const DUAL_WIELD_ONLY: f64 = 4.0;
const ATTACK: f64 = 1.0;

/// The flags of the calculation mode, MAIN's `EFFECTIVE` buff mode: `buffs`, `combat` and
/// `effective`.
const MODE_FLAGS: [&str; 3] = ["buffs", "combat", "effective"];

/// What every active skill of the player is built with.
#[derive(Debug)]
pub(super) struct Builder<'d> {
    data: &'d GameData,
    actor: ActorRef,
    store: StoreId,
    hands: Hands<'d>,
    distance: Option<f64>,
    grenades_use_main_hand: bool,
    alt_quality: AltQuality,
    base_effectiveness: f64,
}

/// An active effect to build: its skill, stat set index, level, quality, gem and gem instance,
/// and whether its level is the one it inherits from the skill its support gem supports.
#[derive(Clone, Copy, Debug)]
pub(super) struct Effect<'s> {
    pub(super) skill: &'s Skill,
    pub(super) stat_set: f64,
    pub(super) grade: Grade,
    pub(super) gem: Option<&'s Gem>,
    pub(super) gem_globals: &'s [Modifier],
    pub(super) source: Option<GemSource>,
    pub(super) inherited: bool,
}

impl Effect<'_> {
    /// The indices into `supports`, its group's applied supports, of those its skill takes:
    /// the support effects of PoB's `effectList`.
    pub(super) fn taken_supports(&self, supports: &[&Skill]) -> Vec<usize> {
        let stat_set = stat_set_index(self.stat_set).and_then(|at| self.skill.stat_sets.get(at));
        create(self.skill, stat_set, supports).supports
    }

    /// Its level as `validateGemLevel` leaves it.
    pub(super) fn valid_level(&self) -> f64 {
        valid_level(self.skill, self.gem, self.grade.level).unwrap_or(self.grade.level)
    }
}

impl<'d> Builder<'d> {
    /// What every active skill of the player is built with, whose hands are `hands` and whose
    /// enemy is `distance` away.
    pub(super) fn new(
        ctx: &mut StageCtx<'_>,
        actor: ActorRef,
        data: &'d GameData,
        hands: Hands<'d>,
        distance: Option<f64>,
    ) -> Result<Self, CalcError> {
        let store = ctx.state().mod_db(actor)?;
        let grenades_use_main_hand = flag(ctx, store, "GrenadesUseMainHandMartialWeapon")?
            || trarthan_ingenuity(ctx, store, data)?;
        let alt_quality = ctx.state().alt_quality();
        let base_effectiveness =
            Tables::new(data).constant(GAME, "SkillDamageBaseEffectiveness")?;
        Ok(Self {
            data,
            actor,
            store,
            hands,
            distance,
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
            inherited: false,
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
        for mode in MODE_FLAGS {
            flags.set(mode);
        }
        let mut disabled = None;
        let requires_shield = has_type(&types, REQUIRES_SHIELD) || flags.contains("shieldAttack");
        if requires_shield && !self.hands.shield {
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
        let valid = valid_level(skill, effect.gem, effect.grade.level);
        let level = valid.unwrap_or(effect.grade.level);
        let totem = totem::totem_base(self.data, &effect, (&types, &flags), level, unsupported)?;
        let (mut cfg, hand_cfgs) = self.cfgs(effect, &types, &flags, (mods, keywords, weapon))?;
        if self.disabled_by_mods(ctx, &cfg)? {
            disabled = Some(DisableReason::Disabled);
        }
        if disabled.is_some() {
            flags = SkillFlags::default();
            flags.set("disable");
        }
        let mod_list = ctx.add_skill(self.actor, SkillId::new(&skill.id)?)?;
        let totem_level = totem.map(|totem| totem.level);
        let (mut buffs, mut data) = (Vec::new(), skill_data::start(effect.inherited, totem_level));
        if disabled.is_none() {
            if valid.is_none() {
                unsupported.add("skills.gem_level");
            }
            let list = SkillModList {
                store: ctx.state().skill(&mod_list)?.mod_list(),
                ctx,
                skill: mod_list.clone(),
            };
            let active = (effect, stat_set_at, level, totem_level);
            let skill_state = (&mut cfg, &mut flags);
            (buffs, data) = self.fill_mod_list(list, active, &taken, skill_state, unsupported)?;
        }
        let reserving = (skill, level, disabled.as_ref());
        set_reservation_inputs(ctx, &mod_list, reserving, &cfg, unsupported)?;
        let mut calc = SkillCalc::new(flags.clone(), data, cfg, hand_cfgs);
        (calc.level, calc.stat_set) = (whole(level), whole(effect.stat_set));
        calc.skill_totem_id = totem.map(|totem| totem.skill_totem_id);
        calc.supports = supports.iter().map(Taken::support_gem).collect();
        ctx.set_skill_calc(&mod_list, calc)?;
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
        })
    }

    /// The skill cfg of `effect`, whose skill has the types `types` and the flags `flags`, and
    /// the cfg of each hand it attacks with, from its mod flags, keyword flags and weapon flags.
    fn cfgs(
        &self,
        effect: Effect<'_>,
        types: &[tc_core::model::SkillTypeId],
        flags: &SkillFlags,
        (mods, keywords, weapon): (ModFlags, KeywordFlags, [ModFlags; 2]),
    ) -> Result<(QueryCfg, [Option<QueryCfg>; 2]), CalcError> {
        let mut cfg = QueryCfg::table();
        cfg.flags = mods | weapon[0];
        cfg.keyword_flags = Some(keywords);
        cfg.skill = self.skill_cfg(effect.skill, types, effect.gem)?;
        let hands = hand_cfgs(flags, &cfg, mods, weapon);
        Ok((cfg, hands))
    }

    /// Sets the skill flags of the stats of `stat_set` at `grade` whose stat map entry, the
    /// skill's own or else the global one, names one and that are not zero.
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
            let mapped = (skill.stat_map.get(stat))
                .or_else(|| self.data.skill_stat_map().get(stat))
                .and_then(|m| m.skill_flag.as_deref());
            if let Some(flag) = mapped.filter(|_| value != 0.0) {
                flags.set(flag);
            }
        }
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

    /// Fills the mod list of the skill of `effect`, with its stat set index from 0 and its
    /// validated level, which takes the supports `taken`; sets `multiStage` and `haveMinion` in
    /// its flags, and returns its buffs and `skillData`.
    fn fill_mod_list(
        &self,
        mut list: SkillModList<'_, '_>,
        (effect, stat_set, level, totem_level): (Effect<'_>, Option<usize>, f64, Option<f64>),
        taken: &[Taken<'_>],
        (cfg, flags): (&mut QueryCfg, &mut SkillFlags),
        unsupported: &mut Unsupported,
    ) -> Result<(Vec<SkillBuff>, SkillData), CalcError> {
        let skill = effect.skill;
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
            inherited: effect.inherited.then_some(effect.grade.level),
            totem_level,
        };
        totem::note_spell_totem(taken, unsupported);
        let instancing = self.instancing();
        let filled = mod_list::build(&mut list, &instancing, active, taken, cfg, unsupported)?;
        if filled.multi_stage {
            flags.set("multiStage");
        }
        let built_list = ["Spectre", "Companion"]
            .iter()
            .any(|n| skill.name.starts_with(n));
        match skill.minion_list.as_deref() {
            Some(_) if built_list => unsupported.add("skills.minion_list"),
            Some([_, ..]) => flags.set("haveMinion"),
            Some([]) | None => {}
        }
        Ok((filled.buffs, filled.data))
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
        let [main, off] = self.hands.weapons.each_ref().map(&mut hand);
        let missing_martial = main_hand_martial && !self.hands.main_hand_weapon;
        let mut main_attack = false;
        match main {
            Hand::Usable(hand_flags, info) if !missing_martial => {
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
                if missing_martial
                    || has_type(types, DUAL_WIELD_ONLY)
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
                    if attacks {
                        weapon[1] = own(hand_flags);
                        off_attack = true;
                    }
                }
                Hand::Unusable(_) => {
                    disabled.get_or_insert(DisableReason::OffHand);
                }
                Hand::Empty if has_type(types, DUAL_WIELD_ONLY) => {
                    disabled.get_or_insert(DisableReason::OffHand);
                }
                // A disabled skill already has a reason, so "No usable weapon equipped" never
                // replaces it.
                Hand::Empty => {}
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

    /// The skill part of the skill cfg: the name without a leading `Vaal `, the id, the types,
    /// the enemy's distance and the gem.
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
        cfg.distance = self.distance;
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
    usize::try_from(whole(index)?.checked_sub(1)?).ok()
}

/// `value` when it is an integer in `[0, u32::MAX]`.
/// Records the inputs of the reservation of the skill `mod_list` at `level`: its cfg, its level's
/// spirit and costs, and its skill data unless the skill is disabled.
fn set_reservation_inputs(
    ctx: &mut StageCtx<'_>,
    mod_list: &SkillRef,
    (skill, level, disabled): (&Skill, f64, Option<&DisableReason>),
    cfg: &QueryCfg,
    unsupported: &mut Unsupported,
) -> Result<(), CalcError> {
    let data = match disabled {
        Some(_) => Vec::new(),
        None => {
            let store = ctx.state().skill(mod_list)?.mod_list();
            store_list_values(ctx, store, cfg, "SkillData")?
        }
    };
    let mut report = |mechanic| unsupported.add(mechanic);
    let inputs = ReservationInputs::new(cfg.clone(), level_of(skill, level), &data, &mut report);
    ctx.set_reservation_inputs(mod_list, inputs)
}

fn whole(value: f64) -> Option<u32> {
    if value.fract() != 0.0 || !(0.0..=4_294_967_295.0).contains(&value) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "value is an integer in [0, u32::MAX], checked above, so the cast is exact"
    )]
    Some(value as u32)
}

/// The cfg of each hand the skill attacks with, `weapon1Cfg` and `weapon2Cfg`: a copy of the
/// skill cfg `cfg` with the skill's mod flags `mods` and the hand's weapon flags, and the
/// hand's own `MainHandAttack` or `OffHandAttack` condition.
fn hand_cfgs(
    flags: &SkillFlags,
    cfg: &QueryCfg,
    mods: ModFlags,
    weapon: [ModFlags; 2],
) -> [Option<QueryCfg>; 2] {
    let hand = |attack: &str, condition: &str, weapon: ModFlags| {
        flags.contains(attack).then(|| {
            let mut hand = cfg.clone();
            hand.flags = mods | weapon;
            hand.set_skill_condition(VarId::from_pob(condition), true);
            hand
        })
    };
    [
        hand("weapon1Attack", "MainHandAttack", weapon[0]),
        hand("weapon2Attack", "OffHandAttack", weapon[1]),
    ]
}

/// `modDB:Flag(nil, name)`.
pub(super) fn flag(ctx: &mut StageCtx<'_>, store: StoreId, name: &str) -> Result<bool, CalcError> {
    let names = [ModName::from_pob(name)];
    ctx.query(|world, budget| world.flag(store, &QueryCfg::default(), &names, budget))
}

/// Whether the raw `Keystone` mods of the ModDb, PoB's `modDB.mods.Keystone`, hold `name`,
/// whatever their tags.
pub(super) fn has_keystone(
    ctx: &mut StageCtx<'_>,
    store: StoreId,
    name: &str,
) -> Result<bool, CalcError> {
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

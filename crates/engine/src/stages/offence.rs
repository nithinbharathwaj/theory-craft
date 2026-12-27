//! The offence family's pass list and schedule entries (docs/design/notes/0010-offence-framework.md
//! §2, §3).
//!
//! `calcs.offence` runs its skill-level sections once, then three loops over a pass list: one
//! `Skill` pass for a skill that is not an attack, else one pass per attacking hand. The stages
//! of a loop run once per pass, hand by hand, on one shared skill state; nothing is reset between
//! hands.

// Behaviour reference: Modules/CalcOffence.lua calcs.offence § configure damage passes
// (lines 2666-2750), the per-pass loops (lines 2845, 3581) and the hand combination
// (lines 3327, 4962) @ 868135ae

pub mod ailments;
pub mod average_dps;
pub mod conversion;
pub mod costs;
pub mod crit;
pub mod damage_effects;
pub mod dot;
pub mod hand_buffs;
pub mod hit_damage;
pub mod leech;
pub(crate) mod mods;
pub mod pass_list;
pub mod per_second_costs;
pub(crate) mod resist;
pub mod skill_data;
pub mod speed;

use std::fmt;

use tc_core::budget::RequestBudget;

use tc_data::GameData;

use crate::{CalcEnv, CalcError, CheckpointId, Hand, Schedule, Scope, SkillFlags, Stage};

pub use self::conversion::{CONVERSION_ORDER, Conversion};

/// The checkpoint after offence, per actor: PoB's `calcs.offence` exit.
pub const AFTER_OFFENCE: CheckpointId = CheckpointId::new("AfterOffence");

/// PoB's buff mode: whether buffs, combat and the enemy's effects count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuffMode {
    /// `UNBUFFED`.
    Unbuffed,
    /// `BUFFED`.
    Buffed,
    /// `COMBAT`.
    Combat,
    /// `EFFECTIVE`, the mode of every calculation outside the calcs tab.
    Effective,
}

impl BuffMode {
    /// `env.mode_buffs`.
    #[must_use]
    pub const fn has_buffs(self) -> bool {
        !matches!(self, Self::Unbuffed)
    }

    /// `env.mode_combat`.
    #[must_use]
    pub const fn in_combat(self) -> bool {
        matches!(self, Self::Combat | Self::Effective)
    }

    /// `env.mode_effective`.
    #[must_use]
    pub const fn is_effective(self) -> bool {
        matches!(self, Self::Effective)
    }
}

/// The hands an attack attacks with: PoB's `weapon1Attack` and `weapon2Attack` flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttackHands {
    /// Neither hand can use the attack.
    Neither,
    /// The main hand only.
    MainHand,
    /// The off hand only.
    OffHand,
    /// Both hands (`bothWeaponAttack`).
    Both,
}

impl AttackHands {
    /// The attacking hands, main hand first.
    #[must_use]
    pub const fn hands(self) -> &'static [Hand] {
        match self {
            Self::Neither => &[],
            Self::MainHand => &[Hand::MainHand],
            Self::OffHand => &[Hand::OffHand],
            Self::Both => &Hand::ALL,
        }
    }
}

/// What `calcs.offence` builds its pass list from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PassList {
    /// A skill that is not an attack: one `Skill` pass writing the actor's own output.
    NonAttack,
    /// An attack: one pass per attacking hand.
    Attack(AttackHands),
}

impl From<&SkillFlags> for PassList {
    fn from(flags: &SkillFlags) -> Self {
        if !flags.contains("attack") {
            return Self::NonAttack;
        }
        Self::Attack(
            match (
                flags.contains("weapon1Attack"),
                flags.contains("weapon2Attack"),
            ) {
                (false, false) => AttackHands::Neither,
                (true, false) => AttackHands::MainHand,
                (false, true) => AttackHands::OffHand,
                (true, true) => AttackHands::Both,
            },
        )
    }
}

/// One pass of an offence loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OffencePass {
    /// The pass of a skill that is not an attack, with no hand.
    Skill,
    /// The pass of one attacking hand, writing that hand's table.
    Hand(Hand),
}

impl PassList {
    /// The passes, in the order each loop runs them.
    pub fn passes(self) -> impl Iterator<Item = OffencePass> {
        let (skill, hands) = match self {
            Self::NonAttack => (Some(OffencePass::Skill), [].as_slice()),
            Self::Attack(attacking) => (None, attacking.hands()),
        };
        skill
            .into_iter()
            .chain(hands.iter().map(|&hand| OffencePass::Hand(hand)))
    }

    /// The hand tables offence creates, empty, before the first loop: both for any attack, even
    /// a hand that does not attack, and none otherwise.
    #[must_use]
    pub const fn tables(self) -> &'static [Hand] {
        match self {
            Self::NonAttack => &[],
            Self::Attack(_) => &Hand::ALL,
        }
    }
}

/// The stages of one actor's offence, in the order they run.
///
/// The order, the per-pass scopes and the checkpoint are fixed here; each stage fills its slot.
#[derive(Clone, Copy)]
pub struct OffenceStages<'s> {
    /// Skill data, area, duration and cooldown (`offence.skill_data`).
    pub skill_data: &'s dyn Stage,
    /// Costs (`offence.costs`).
    pub costs: &'s dyn Stage,
    /// The conversion table (`offence.conversion`).
    pub conversion: &'s dyn Stage,
    /// The pass list and each hand's weapon source (`offence.pass_list`).
    pub pass_list: &'s dyn Stage,
    /// Hit chance, accuracy and speed, per pass (`offence.hit_chance_speed`).
    pub hit_chance_speed: &'s dyn Stage,
    /// The hit chance and speed of both hands combined, and the DPS multipliers
    /// (`offence.combine_speed`).
    pub combine_speed: &'s dyn Stage,
    /// Exert and warcry members, buff uptimes and their damage effects, per pass
    /// (`offence.hand_buffs`).
    pub hand_buffs: &'s dyn Stage,
    /// Critical hits, per pass (`offence.crit`).
    pub crit: &'s dyn Stage,
    /// Double and triple damage, the DPS multiplier, culling and reservation DPS, per pass
    /// (`offence.damage_effects`).
    pub damage_effects: &'s dyn Stage,
    /// The gain table, base and hit damage, per pass (`offence.hit_damage`).
    pub hit_damage: &'s dyn Stage,
    /// Leech, gain on hit and on kill, and enemy regeneration, per pass (`offence.leech`).
    pub leech: &'s dyn Stage,
    /// Average damage and DPS, per pass (`offence.average_dps`).
    pub average_dps: &'s dyn Stage,
    /// The crit, damage and DPS of both hands combined (`offence.combine_dps`).
    pub combine_dps: &'s dyn Stage,
    /// The leech of both hands combined, per hit and per second (`offence.combine_leech`).
    pub combine_leech: &'s dyn Stage,
    /// The enemy's ailment threshold (`offence.ailment_threshold`).
    pub ailment_threshold: &'s dyn Stage,
    /// The legacy and knockback chances, per pass (`offence.secondary_chances`).
    pub secondary_chances: &'s dyn Stage,
    /// The chance of each ailment, per pass (`offence.ailment_chances`).
    pub ailment_chances: &'s dyn Stage,
    /// The chances of the non-damaging ailments, the buildups and exposure, per pass
    /// (`offence.nondamaging_chances`).
    pub nondamaging_chances: &'s dyn Stage,
    /// What each damaging ailment deals, per pass (`offence.damaging_ailments`).
    pub damaging_ailments: &'s dyn Stage,
    /// What the non-damaging ailments, knockback and stun do, per pass
    /// (`offence.nondamaging_ailments`).
    pub nondamaging_ailments: &'s dyn Stage,
    /// The ailments of both hands combined (`offence.combine_ailments`).
    pub combine_ailments: &'s dyn Stage,
    /// The non-damaging ailments of both hands combined (`offence.combine_nondamaging`).
    pub combine_nondamaging: &'s dyn Stage,
    /// The skill's own damage over time (`offence.skill_dot`).
    pub skill_dot: &'s dyn Stage,
    /// The cost per second of each upfront cost (`offence.per_second_costs`).
    pub per_second_costs: &'s dyn Stage,
    /// The combined DPS of hits, ailments and damage over time (`offence.combined_dps`).
    pub combined_dps: &'s dyn Stage,
}

impl<'s> OffenceStages<'s> {
    /// Appends offence for `scope`'s actor and skill to the open pass of `schedule`: the
    /// skill-level stages, the per-pass loops over `passes` with each pass's hand, the
    /// combining stages, then [`AFTER_OFFENCE`].
    ///
    /// # Errors
    ///
    /// [`ScheduleProblem::RunOutsidePass`](crate::ScheduleProblem::RunOutsidePass) when no pass
    /// is open; [`CalcError::BudgetExceeded`].
    pub fn push(
        &self,
        schedule: &mut Schedule<'s>,
        scope: &Scope,
        passes: PassList,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        let in_pass = |pass| match pass {
            OffencePass::Skill => scope.clone(),
            OffencePass::Hand(hand) => scope.clone().with_hand(hand),
        };
        for stage in [self.skill_data, self.costs, self.conversion, self.pass_list] {
            schedule.invoke(stage, scope.clone(), budget)?;
        }
        for pass in passes.passes() {
            schedule.invoke(self.hit_chance_speed, in_pass(pass), budget)?;
        }
        schedule.invoke(self.combine_speed, scope.clone(), budget)?;
        for pass in passes.passes() {
            for stage in [
                self.hand_buffs,
                self.crit,
                self.damage_effects,
                self.hit_damage,
                self.leech,
                self.average_dps,
            ] {
                schedule.invoke(stage, in_pass(pass), budget)?;
            }
        }
        schedule.invoke(self.combine_dps, scope.clone(), budget)?;
        schedule.invoke(self.combine_leech, scope.clone(), budget)?;
        schedule.invoke(self.ailment_threshold, scope.clone(), budget)?;
        for pass in passes.passes() {
            for stage in [
                self.secondary_chances,
                self.ailment_chances,
                self.nondamaging_chances,
                self.damaging_ailments,
                self.nondamaging_ailments,
            ] {
                schedule.invoke(stage, in_pass(pass), budget)?;
            }
        }
        for stage in [
            self.combine_ailments,
            self.combine_nondamaging,
            self.skill_dot,
            self.per_second_costs,
            self.combined_dps,
        ] {
            schedule.invoke(stage, scope.clone(), budget)?;
        }
        schedule.checkpoint(AFTER_OFFENCE, scope.clone(), budget)
    }

    /// Appends offence for a disabled skill to the open pass of `schedule`: only the skill data
    /// stage, which stops at the disabled skill, then [`AFTER_OFFENCE`].
    ///
    /// # Errors
    ///
    /// As [`push`](Self::push).
    pub fn push_disabled(
        &self,
        schedule: &mut Schedule<'s>,
        scope: &Scope,
        budget: &mut RequestBudget,
    ) -> Result<(), CalcError> {
        schedule.invoke(self.skill_data, scope.clone(), budget)?;
        schedule.checkpoint(AFTER_OFFENCE, scope.clone(), budget)
    }

    pub(crate) fn in_order(&self) -> [&'s dyn Stage; 25] {
        [
            self.skill_data,
            self.costs,
            self.conversion,
            self.pass_list,
            self.hit_chance_speed,
            self.combine_speed,
            self.hand_buffs,
            self.crit,
            self.damage_effects,
            self.hit_damage,
            self.leech,
            self.average_dps,
            self.combine_dps,
            self.combine_leech,
            self.ailment_threshold,
            self.secondary_chances,
            self.ailment_chances,
            self.nondamaging_chances,
            self.damaging_ailments,
            self.nondamaging_ailments,
            self.combine_ailments,
            self.combine_nondamaging,
            self.skill_dot,
            self.per_second_costs,
            self.combined_dps,
        ]
    }
}

/// The offence stages of one calculation, built from the game data and the env.
#[derive(Debug)]
pub struct Offence<'d> {
    skill_data: skill_data::SkillStats<'d>,
    costs: costs::Costs<'d>,
    conversion: Conversion,
    pass_list: pass_list::ConfigurePasses<'d>,
    hit_chance_speed: speed::HitChanceSpeed<'d>,
    combine_speed: speed::CombineSpeed<'d>,
    hand_buffs: hand_buffs::HandBuffs<'d>,
    crit: crit::Crit,
    damage_effects: damage_effects::DamageEffects,
    hit_damage: hit_damage::HitDamage<'d>,
    leech: leech::Leech,
    average_dps: average_dps::AverageDps,
    combine_dps: average_dps::CombineDps<'d>,
    combine_leech: leech::CombineLeech,
    ailment_threshold: ailments::AilmentThreshold,
    secondary_chances: ailments::SecondaryChances,
    ailment_chances: ailments::AilmentChances,
    nondamaging_chances: ailments::NonDamagingChances,
    damaging_ailments: ailments::DamagingAilments,
    nondamaging_ailments: ailments::NonDamagingEffects<'d>,
    combine_ailments: ailments::CombineAilments,
    combine_nondamaging: ailments::CombineNonDamaging,
    skill_dot: dot::SkillDot,
    per_second_costs: per_second_costs::PerSecondCosts,
    combined_dps: dot::CombinedDps,
}

impl<'d> Offence<'d> {
    /// The stages reading `data`, in `env`'s buff mode, class and config.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a constant or table a stage reads.
    pub fn new(data: &'d GameData, env: &CalcEnv) -> Result<Self, CalcError> {
        let (mode, config) = (env.buffs, &env.offence);
        Ok(Self {
            skill_data: skill_data::SkillStats::new(data),
            costs: costs::Costs::new(data),
            conversion: Conversion,
            pass_list: pass_list::ConfigurePasses::new(data, env.class_id),
            hit_chance_speed: speed::HitChanceSpeed::new(data, mode),
            combine_speed: speed::CombineSpeed::new(data, config.speed_repeat),
            hand_buffs: hand_buffs::HandBuffs::new(data, mode, config.ruthless)?,
            crit: crit::Crit::new(data, mode, config.crit_repeat)?,
            damage_effects: damage_effects::DamageEffects::new(data, mode)?,
            hit_damage: hit_damage::HitDamage::new(data, mode, config.hit_damage)?,
            leech: leech::Leech::new(data)?,
            average_dps: average_dps::AverageDps::new(config.pvp),
            combine_dps: average_dps::CombineDps::new(data),
            combine_leech: leech::CombineLeech::new(data, env.enemy_level)?,
            ailment_threshold: ailments::AilmentThreshold::new(data, env.enemy_level),
            secondary_chances: ailments::SecondaryChances::new(),
            ailment_chances: ailments::AilmentChances::new(data, config.ailment_mode)?,
            nondamaging_chances: ailments::NonDamagingChances::new(
                data,
                config.ailment_mode,
                env.enemy_level,
            )?,
            damaging_ailments: ailments::DamagingAilments::new(
                data,
                mode,
                config.hit_damage.enemy_resists,
            )?,
            nondamaging_ailments: ailments::NonDamagingEffects::new(data, mode)?,
            combine_ailments: ailments::CombineAilments,
            combine_nondamaging: ailments::CombineNonDamaging,
            skill_dot: dot::SkillDot::new(data, mode, config.hit_damage.enemy_resists)?,
            per_second_costs: per_second_costs::PerSecondCosts,
            combined_dps: dot::CombinedDps::new(data)?,
        })
    }

    /// The stages, lent in schedule order.
    #[must_use]
    pub fn stages(&self) -> OffenceStages<'_> {
        OffenceStages {
            skill_data: &self.skill_data,
            costs: &self.costs,
            conversion: &self.conversion,
            pass_list: &self.pass_list,
            hit_chance_speed: &self.hit_chance_speed,
            combine_speed: &self.combine_speed,
            hand_buffs: &self.hand_buffs,
            crit: &self.crit,
            damage_effects: &self.damage_effects,
            hit_damage: &self.hit_damage,
            leech: &self.leech,
            average_dps: &self.average_dps,
            combine_dps: &self.combine_dps,
            combine_leech: &self.combine_leech,
            ailment_threshold: &self.ailment_threshold,
            secondary_chances: &self.secondary_chances,
            ailment_chances: &self.ailment_chances,
            nondamaging_chances: &self.nondamaging_chances,
            damaging_ailments: &self.damaging_ailments,
            nondamaging_ailments: &self.nondamaging_ailments,
            combine_ailments: &self.combine_ailments,
            combine_nondamaging: &self.combine_nondamaging,
            skill_dot: &self.skill_dot,
            per_second_costs: &self.per_second_costs,
            combined_dps: &self.combined_dps,
        }
    }
}

impl fmt::Debug for OffenceStages<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids = self.in_order().map(|stage| stage.id());
        f.debug_tuple("OffenceStages").field(&ids).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OffenceConfig;
    use crate::test_data::DATA;

    #[test]
    fn offence_lends_the_twenty_five_stages_in_schedule_order() {
        let env = CalcEnv {
            buffs: BuffMode::Effective,
            class_id: 1,
            enemy_level: 82.0,
            offence: OffenceConfig::from_inputs(|_| None),
        };
        let offence = Offence::new(&DATA, &env).unwrap();
        let ids = offence.stages().in_order().map(|stage| stage.id().name());
        let want = [
            "offence.skill_data",
            "offence.costs",
            "offence.conversion",
            "offence.pass_list",
            "offence.hit_chance_speed",
            "offence.combine_speed",
            "offence.hand_buffs",
            "offence.crit",
            "offence.damage_effects",
            "offence.hit_damage",
            "offence.leech",
            "offence.average_dps",
            "offence.combine_dps",
            "offence.combine_leech",
            "offence.ailment_threshold",
            "offence.secondary_chances",
            "offence.ailment_chances",
            "offence.nondamaging_chances",
            "offence.damaging_ailments",
            "offence.nondamaging_ailments",
            "offence.combine_ailments",
            "offence.combine_nondamaging",
            "offence.skill_dot",
            "offence.per_second_costs",
            "offence.combined_dps",
        ];
        assert_eq!(ids, want);
    }

    #[test]
    fn a_non_attack_has_one_skill_pass_and_no_hand_table() {
        let list = PassList::NonAttack;
        assert_eq!(list.passes().collect::<Vec<_>>(), [OffencePass::Skill]);
        assert!(list.tables().is_empty());
    }

    #[test]
    fn skill_flags_give_the_pass_list_from_attack_and_each_hand_flag() {
        let cases: [(&[&str], PassList); 6] = [
            (&[], PassList::NonAttack),
            (&["weapon1Attack", "weapon2Attack"], PassList::NonAttack),
            (&["attack"], PassList::Attack(AttackHands::Neither)),
            (
                &["attack", "weapon1Attack"],
                PassList::Attack(AttackHands::MainHand),
            ),
            (
                &["attack", "weapon2Attack"],
                PassList::Attack(AttackHands::OffHand),
            ),
            (
                &["attack", "weapon1Attack", "weapon2Attack"],
                PassList::Attack(AttackHands::Both),
            ),
        ];
        for (names, want) in cases {
            let mut flags = SkillFlags::default();
            for name in names {
                flags.set(name);
            }
            assert_eq!(PassList::from(&flags), want, "{names:?}");
        }
    }

    #[test]
    fn an_attack_has_a_pass_per_attacking_hand_and_both_tables() {
        let cases = [
            (AttackHands::Neither, vec![]),
            (
                AttackHands::MainHand,
                vec![OffencePass::Hand(Hand::MainHand)],
            ),
            (AttackHands::OffHand, vec![OffencePass::Hand(Hand::OffHand)]),
            (
                AttackHands::Both,
                vec![
                    OffencePass::Hand(Hand::MainHand),
                    OffencePass::Hand(Hand::OffHand),
                ],
            ),
        ];
        for (hands, passes) in cases {
            let list = PassList::Attack(hands);
            assert_eq!(list.passes().collect::<Vec<_>>(), passes, "{hands:?}");
            assert_eq!(list.tables(), Hand::ALL, "{hands:?}");
        }
    }
}

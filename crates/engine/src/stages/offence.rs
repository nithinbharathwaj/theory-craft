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

pub mod average_dps;
pub mod conversion;
pub mod costs;
pub mod crit;
pub mod damage_effects;
pub mod hand_buffs;
pub mod hit_damage;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the offence stages of M3-09 to M3-15 query through it"
    )
)]
pub(crate) mod mods;
pub mod pass_list;
pub mod skill_data;
pub mod speed;

use std::fmt;

use tc_core::budget::RequestBudget;

use crate::{CalcError, CheckpointId, Hand, Schedule, Scope, SkillFlags, Stage};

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
    /// Average damage and DPS, per pass (`offence.average_dps`).
    pub average_dps: &'s dyn Stage,
    /// The crit, damage and DPS of both hands combined (`offence.combine_dps`).
    pub combine_dps: &'s dyn Stage,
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
                self.average_dps,
            ] {
                schedule.invoke(stage, in_pass(pass), budget)?;
            }
        }
        schedule.invoke(self.combine_dps, scope.clone(), budget)?;
        schedule.checkpoint(AFTER_OFFENCE, scope.clone(), budget)
    }

    fn in_order(&self) -> [&'s dyn Stage; 12] {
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
            self.average_dps,
            self.combine_dps,
        ]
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

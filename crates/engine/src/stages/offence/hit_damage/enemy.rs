//! What the enemy leaves of a hit in effective mode: its damage taken, and the physical damage
//! reduction or the resistance the hit meets.

// Behaviour reference: Modules/CalcOffence.lua calcResistForType (lines 829-843), useThisResist
// (lines 3575-3577), calcs.offence § hit damage, resistances and damage taken (lines 4426-4562)
// @ 868135ae

use tc_core::calc::damage::DamageType;
use tc_core::calc::hit_damage::{
    DamageTaken, Penetration, PhysicalReduction, ResistRule, armour_reduction,
    effective_multiplier, effective_resist, enemy_armour, enemy_max_resist, enemy_resist,
};
use tc_core::calc::pob_math::lua;
use tc_core::model::ModKind;

use super::{HitDamage, Pass, not_a_number};
use crate::stages::offence::mods::{Mods, actor_number, lua_number};
use crate::{ActorRef, CalcError, CfgSel, DiagnosticKind, StageCtx};

/// The mechanic reported when a hit would give the enemy the armour it breaks below zero to as
/// an override, which needs PoB's `GlobalEffect` tag.
pub const ARMOUR_BREAK_BELOW_ZERO: &str = "offence.armour_break_below_zero";

/// The resistance a non-physical hit meets before penetration, and what penetrates it.
struct Resisted {
    resist: f64,
    pen: Penetration,
    elemental_taken: bool,
}

impl HitDamage<'_> {
    /// The enemy's multiplier on a hit of `kind` whose average before mitigation is `average`.
    pub(super) fn enemy_multiplier(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        kind: DamageType,
        average: f64,
    ) -> Result<f64, CalcError> {
        let cfg = pass.at.cfg();
        let names = &self.names.types[kind];
        let mut taken = DamageTaken {
            increased: pass.enemy.sum(ctx, ModKind::Inc, cfg, &names.taken)?,
            more: pass.enemy.more(ctx, cfg, &names.taken)?,
        };
        let resisted = if kind == DamageType::Physical {
            Resisted {
                resist: self.physical_resist(ctx, pass, average)?,
                pen: Penetration::default(),
                elemental_taken: false,
            }
        } else {
            self.resisted(ctx, pass, kind)?
        };
        if resisted.elemental_taken {
            let names = &self.names.elemental_taken;
            taken.increased += pass.enemy.sum(ctx, ModKind::Inc, cfg, names)?;
        }
        let invert = if kind.is_elemental() {
            let names = &self.names.invert_chance;
            let chance = pass.mods.sum(ctx, ModKind::Chance, cfg, names)?;
            lua::max(lua::min(chance, 1.0), 0.0)
        } else {
            0.0
        };
        taken.increased += self.situational_taken(ctx, pass)?;
        let uses_resist = self.uses_resist(ctx, pass, kind)?;
        let elemental_flag = |ctx: &mut StageCtx<'_>, mods: Mods, names| {
            Ok::<_, CalcError>(kind.is_elemental() && mods.flag(ctx, cfg, names)?)
        };
        let fixed = elemental_flag(ctx, pass.mods, &self.names.cannot_pen_ignore)?;
        let ignore_non_negative = elemental_flag(ctx, pass.actor, &self.names.ignore_non_negative)?;
        let rule = match (fixed, ignore_non_negative) {
            (true, _) => ResistRule::Fixed,
            (false, true) => ResistRule::IgnoreNonNegative,
            (false, false) => ResistRule::Penetrable,
        };
        let resist = (fixed || uses_resist)
            .then(|| effective_resist(resisted.resist, resisted.pen, rule, invert));
        Ok(effective_multiplier(taken, resist))
    }

    /// The damage taken every hit of the skill adds: projectile, projectile attack, trap and
    /// mine.
    fn situational_taken(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let names = &self.names;
        let mut increased = 0.0;
        for (applies, name) in [
            (pass.projectile, &names.projectile_taken),
            (
                pass.projectile && pass.attack,
                &names.projectile_attack_taken,
            ),
            (pass.trap_or_mine, &names.trap_mine_taken),
        ] {
            if applies {
                increased += pass.enemy.sum(ctx, ModKind::Inc, CfgSel::Nil, name)?;
            }
        }
        Ok(increased)
    }

    /// PoB's `useThisResist`: neither the hit nor the enemy ignores the resistance.
    fn uses_resist(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        kind: DamageType,
    ) -> Result<bool, CalcError> {
        let names = &self.names.types[kind];
        Ok(!pass.mods.flag(ctx, pass.at.cfg(), &names.ignore_resist)?
            && !pass
                .enemy
                .flag(ctx, CfgSel::Nil, &names.enemy_ignores_resist)?)
    }

    /// The resistance a hit of a non-physical `kind` meets, which may be another element's.
    fn resisted(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        kind: DamageType,
    ) -> Result<Resisted, CalcError> {
        let cfg = pass.at.cfg();
        let names = &self.names;
        let flag = |ctx: &mut StageCtx<'_>, name| pass.mods.flag(ctx, cfg, name);
        let highest = flag(ctx, &names.chaos_highest)?;
        let other_element = match kind {
            DamageType::Chaos => highest || flag(ctx, &names.chaos_lowest)?,
            _ => flag(ctx, &names.elemental_lowest)?,
        };
        let mut resist = self.resist(ctx, pass, kind)?;
        let mut used = kind;
        if other_element {
            for element in [DamageType::Lightning, DamageType::Cold, DamageType::Fire] {
                if element == kind || !self.uses_resist(ctx, pass, element)? {
                    continue;
                }
                let current = self.resist(ctx, pass, element)?;
                let replaces = if highest {
                    resist < current
                } else {
                    resist > current
                };
                if replaces {
                    resist = current;
                    used = element;
                }
            }
        }
        Ok(Resisted {
            resist,
            pen: self.penetration(ctx, pass, used)?,
            elemental_taken: kind.is_elemental(),
        })
    }

    /// The penetration of the resistance of `used`.
    fn penetration(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        used: DamageType,
    ) -> Result<Penetration, CalcError> {
        let cfg = pass.at.cfg();
        let names = &self.names.types[used];
        let pen = pass.mods.sum(ctx, ModKind::Base, cfg, &names.pen)?;
        let min = if used.is_elemental() {
            pass.mods.sum(ctx, ModKind::Base, cfg, &names.min_pen)?
        } else {
            0.0
        };
        Ok(Penetration { pen, min })
    }

    /// PoB's `calcResistForType`: the enemy's resistance of `kind` with the pass's cfg.
    fn resist(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        kind: DamageType,
    ) -> Result<f64, CalcError> {
        let cfg = pass.at.cfg();
        let names = &self.names.types[kind];
        let resist_override = pass
            .enemy
            .override_value(ctx, cfg, &names.resist_override)?;
        let constants = &self.constants;
        let max = if pass
            .enemy
            .flag(ctx, CfgSel::Nil, &self.names.do_not_change_max_resist)?
        {
            constants.enemy_max_resist
        } else {
            let config = self.config.enemy_resists[kind];
            enemy_max_resist(config, constants.enemy_max_resist, constants.max_resist_cap)
        };
        let resist = match resist_override {
            Some(value) => lua_number(&value).ok_or_else(|| not_a_number("resist override"))?,
            None if pass.player.flag(ctx, CfgSel::Nil, &names.equal_to_yours)? => {
                actor_number(ctx, ActorRef::Player, &names.resist_stat)?
                    .ok_or_else(|| not_a_number("player resist"))?
            }
            None => {
                let base = pass.enemy.sum(ctx, ModKind::Base, cfg, &names.resist)?;
                base * lua::max(pass.enemy.modifier(ctx, cfg, &names.resist)?, 0.0)
            }
        };
        Ok(enemy_resist(resist, max, constants.resist_floor))
    }

    /// The physical damage reduction a hit with average `average` meets.
    fn physical_resist(
        &self,
        ctx: &mut StageCtx<'_>,
        pass: &Pass,
        average: f64,
    ) -> Result<f64, CalcError> {
        let cfg = pass.at.cfg();
        let names = &self.names;
        let armour = self.enemy_armour(ctx, pass)?;
        let ignore_armour = pass
            .mods
            .sum(ctx, ModKind::Base, cfg, &names.ignore_armour_chance)?;
        let ignore_armour = lua::min(ignore_armour / 100.0, 1.0);
        let ignored = if pass.mods.flag(ctx, cfg, &names.ignore_armour)? {
            armour
        } else {
            pass.enemy.val(ctx, CfgSel::Nil, &names.ignored_armour)?
        };
        let armour = enemy_armour(armour, ignored);
        let as_though = pass.mods.more(ctx, cfg, &names.armour_as_though)?;
        let reduction = armour_reduction(armour, average * as_though, self.constants.armour_ratio);
        let chance = pass
            .mods
            .sum(ctx, ModKind::Base, cfg, &names.ignore_reduction_chance)?;
        let chance = self.config.ignore_chance_mode.resolve(chance);
        if pass.mods.flag(ctx, cfg, &names.ignore_reduction)? || chance >= 100.0 {
            return Ok(0.0);
        }
        let enemy = pass
            .enemy
            .sum(ctx, ModKind::Base, CfgSel::Nil, &names.physical_reduction)?;
        let added = pass
            .mods
            .sum(ctx, ModKind::Base, cfg, &names.enemy_physical_reduction)?;
        let partial = &names.partial_ignore_reduction;
        let reduction = PhysicalReduction {
            flat: enemy + added,
            armour: reduction,
            ignore_armour,
            partial_ignore: pass.mods.sum(ctx, ModKind::Base, CfgSel::Nil, partial)?,
            ignore_chance: chance,
        };
        Ok(reduction.resist(self.constants.reduction_caps))
    }

    /// The enemy's armour: its override, else its armour, which can be broken below zero down
    /// to minus the armour the config gives it.
    fn enemy_armour(&self, ctx: &mut StageCtx<'_>, pass: &Pass) -> Result<f64, CalcError> {
        let names = &self.names;
        let mut minimum = 0.0;
        let below_zero = pass
            .actor
            .condition(ctx, pass.at.cfg(), &names.can_break_below_zero)?;
        if below_zero == Some(true) {
            let config = CfgSel::Given(&self.config_source);
            minimum = -pass.enemy.sum(ctx, ModKind::Base, config, &names.armour)?;
            let broken = pass
                .enemy
                .condition(ctx, CfgSel::Nil, &names.broken_below_zero_max)?;
            let overridden = pass.enemy.override_value(ctx, CfgSel::Nil, &names.armour)?;
            let unsupported = DiagnosticKind::Unsupported {
                mechanic: ARMOUR_BREAK_BELOW_ZERO,
            };
            let reported = ctx
                .state()
                .diagnostics()
                .iter()
                .any(|diagnostic| diagnostic.kind == unsupported);
            if broken == Some(true) && overridden.is_none() && !reported {
                ctx.diagnose(unsupported)?;
            }
        }
        match pass.enemy.override_value(ctx, CfgSel::Nil, &names.armour)? {
            Some(value) => lua_number(&value).ok_or_else(|| not_a_number("Armour")),
            None => {
                let armour = pass.enemy.val(ctx, CfgSel::Nil, &names.armour_name)?;
                Ok(lua::max(armour, minimum))
            }
        }
    }
}

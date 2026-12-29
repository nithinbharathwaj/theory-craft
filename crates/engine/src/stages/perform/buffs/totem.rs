//! The copies of the player's auras a main totem skill's totems get (design note 0034 §3).

// Behaviour reference: src/Modules/CalcPerform.lua calcs.perform § buffs, Aura (lines
// 2566-2601), § extra auras (lines 3438-3452) @ 868135ae

use tc_core::calc::pob_math::lua;
use tc_core::model::{ModName, ModValue, Modifier, VarId};

use super::{AURA_TOTEM_EFFECT, Gathered, LoopSkill, affected_by};
use crate::{CalcError, SkillBuff, SkillRef, StageCtx};

/// The mods of an extra aura a totem never gets.
const NOT_FOR_TOTEMS: [&str; 3] = ["Speed", "CritMultiplier", "CritChance"];

/// The totems' copy of the aura `buff` of `skill`, with the `ExtraAuraEffect` mods `extra`:
/// each defence mod among them renamed `Totem<name>` and scaled, merged as the buff
/// `Totem <name>`, which may be empty. The main skill `main` is marked affected by the aura.
pub(super) fn aura_copy(
    ctx: &mut StageCtx<'_>,
    main: &SkillRef,
    skill: &LoopSkill,
    buff: &SkillBuff,
    extra: &[Modifier],
    gathered: &mut Gathered,
) -> Result<(), CalcError> {
    ctx.set_skill_condition(main, affected_by(&buff.name), true)?;
    ctx.set_skill_condition(main, VarId::from_pob("AffectedByAura"), true)?;
    let on = skill.on();
    let scale = on.effect(ctx, &AURA_TOTEM_EFFECT, &AURA_TOTEM_EFFECT)?;
    let scale = lua::max(scale, 0.0);
    let mut src = Vec::new();
    for modifier in extra.iter().chain(&buff.mods) {
        ctx.charge_iter(1)?;
        let name = modifier.name.to_pob();
        if !is_totem_defence(&name) {
            continue;
        }
        let mut copy = modifier.clone();
        copy.name = ModName::from_pob(&format!("Totem{name}"));
        if !scale.total_cmp(&1.0).is_eq() {
            scale_value(&mut copy, scale);
        }
        src.push(copy);
    }
    gathered.buffs.merge(&format!("Totem {}", buff.name), src);
    Ok(())
}

/// The totems' copy of the extra aura mod `modifier`, `None` for a mod totems never get:
/// renamed `Condition:Totem…` for a condition, else `Totem<name>`, and not scaled.
pub(super) fn extra_aura_copy(modifier: &Modifier) -> Option<Modifier> {
    let name = modifier.name.to_pob();
    if NOT_FOR_TOTEMS.contains(&name.as_str()) {
        return None;
    }
    let renamed = name.replace("Condition:", "Condition:Totem");
    let renamed = if renamed == name {
        format!("Totem{name}")
    } else {
        renamed
    };
    let mut copy = modifier.clone();
    copy.name = ModName::from_pob(&renamed);
    Some(copy)
}

/// Whether the totems get a copy of a mod named `name`: energy shield, armour, evasion, or a
/// name `Resist?M?a?x?$` matches.
fn is_totem_defence(name: &str) -> bool {
    if matches!(name, "EnergyShield" | "Armour" | "Evasion") {
        return true;
    }
    name.match_indices("Resis")
        .any(|(at, found)| ordered_subset(name.get(at + found.len()..).unwrap_or_default()))
}

/// Whether `rest` is `t`, `M`, `a` and `x`, each at most once and in that order.
fn ordered_subset(rest: &str) -> bool {
    let mut optional = "tMax".chars();
    rest.chars()
        .all(|c| optional.by_ref().any(|wanted| wanted == c))
}

/// Scales a whole number to two decimals and keeps its integer part, and multiplies any other
/// number, in the mod's value or the mod its value table holds.
fn scale_value(modifier: &mut Modifier, scale: f64) {
    match &mut modifier.value {
        ModValue::Number(value) => *value = scaled(*value, scale),
        ModValue::Table(table) => {
            if let Some(mut nested) = table.set_nested_mod(None) {
                if let ModValue::Number(value) = &mut nested.value {
                    *value = scaled(*value, scale);
                }
                table.set_nested_mod(Some(nested));
            }
        }
        _ => {}
    }
}

fn scaled(value: f64, scale: f64) -> f64 {
    if lua::floor(value).total_cmp(&value).is_eq() {
        (lua::floor(value * scale * 100.0 + 0.5) / 100.0).trunc()
    } else {
        value * scale
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totems_copy_defences_and_names_matching_the_resist_pattern() {
        for name in [
            "EnergyShield",
            "Armour",
            "Evasion",
            "FireResist",
            "ColdResistMax",
            "ElementalResist",
            "FireResis",
            "ChaosResisx",
            "LightningResistMa",
        ] {
            assert!(is_totem_defence(name), "{name}");
        }
        for name in [
            "ArmourOnShield",
            "FireResistOverCap",
            "ResistMaxx",
            "Life",
            "ResistxM",
        ] {
            assert!(!is_totem_defence(name), "{name}");
        }
    }

    #[test]
    fn whole_numbers_round_to_hundredths_then_truncate_and_fractions_multiply() {
        assert_eq!(scaled(10.0, 1.255), 12.0);
        assert_eq!(scaled(10.0, 1.999), 19.0);
        assert_eq!(scaled(10.0, 1.9999), 20.0);
        assert_eq!(scaled(-10.0, 1.255), -12.0);
        assert_eq!(scaled(0.5, 1.5), 0.75);
    }
}

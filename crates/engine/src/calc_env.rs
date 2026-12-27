//! The env inputs of one calculation: what `initEnv` puts on `env` and the stages take when they
//! are built (design note 0015 §2).

// Behaviour reference: Modules/CalcSetup.lua calcs.initEnv § env inputs and buff mode (lines
// 879-891, 944-967); Classes/ConfigTab.lua ConfigTabClass:UpdateLevel (lines 1189-1195);
// Modules/ConfigOptions.lua enemyIsBoss (lines 2023-2170); Modules/CalcOffence.lua config reads
// (lines 831, 1288-1365, 3314, 3820, 3978-3981, 4594, 4865-4878) @ 868135ae

use tc_build::{Build, ConfigValue};
use tc_core::calc::crit;
use tc_core::calc::damage::{DamageType, DamageTypeMap};
use tc_core::calc::hand_buffs::RuthlessMode;
use tc_core::calc::hit_damage::IgnoreChanceMode;
use tc_core::calc::pob_math::lua;
use tc_data::{ConfigInput, GameData};

use crate::CalcError;
use crate::offence::BuffMode;
use crate::offence::ailments::AilmentMode;
use crate::offence::average_dps::PvpScaling;
use crate::offence::hit_damage::{Equilibrium, HitDamageConfig};
use crate::offence::speed::RepeatMode;
use crate::setup::Setup;
use crate::stages::setup::tables::Tables;

/// The enemy level placeholder the config tab sets for a Guardian or Pinnacle boss.
const PINNACLE_ENEMY_LEVEL: f64 = 82.0;

/// A config input value, borrowed from where the inputs are held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputValue<'a> {
    /// A number.
    Number(f64),
    /// A string.
    Text(&'a str),
    /// A boolean.
    Boolean(bool),
}

impl<'a> InputValue<'a> {
    /// The string, for an input offence compares with strings.
    #[must_use]
    pub const fn text(self) -> Option<&'a str> {
        match self {
            Self::Text(text) => Some(text),
            Self::Number(_) | Self::Boolean(_) => None,
        }
    }

    /// Whether Lua takes the value as true: anything but `false`.
    #[must_use]
    pub const fn is_truthy(self) -> bool {
        !matches!(self, Self::Boolean(false))
    }
}

impl<'a> From<&'a ConfigValue> for InputValue<'a> {
    fn from(value: &'a ConfigValue) -> Self {
        match value {
            ConfigValue::Number(number) => Self::Number(*number),
            ConfigValue::Text(text) => Self::Text(text),
            ConfigValue::Boolean(flag) => Self::Boolean(*flag),
        }
    }
}

impl<'a> From<&'a ConfigInput> for InputValue<'a> {
    fn from(value: &'a ConfigInput) -> Self {
        match value {
            ConfigInput::Number(number) => Self::Number(*number),
            ConfigInput::Text(text) => Self::Text(text),
            ConfigInput::Boolean(flag) => Self::Boolean(*flag),
        }
    }
}

/// How the config tab uses an input that offence reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InputUse {
    /// Only the calculation reads it.
    Read,
    /// Its option also adds mods, which the config defaults hold only for the default value.
    Applied,
}

/// The config inputs [`OffenceConfig::from_inputs`] reads, with how the config tab uses each.
pub const OFFENCE_INPUTS: [(&str, InputUse); 10] = [
    ("repeatMode", InputUse::Applied),
    ("ruthlessSupportMode", InputUse::Read),
    ("EEIgnoreHitDamage", InputUse::Read),
    (
        "ChanceToIgnoreEnemyPhysicalDamageReductionMode",
        InputUse::Read,
    ),
    ("PvpScaling", InputUse::Read),
    ("enemyLightningResist", InputUse::Applied),
    ("enemyColdResist", InputUse::Applied),
    ("enemyFireResist", InputUse::Applied),
    ("enemyChaosResist", InputUse::Applied),
    ("ailmentMode", InputUse::Read),
];

/// The config each offence stage reads, typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OffenceConfig {
    /// `repeatMode`, as crit compares it.
    pub crit_repeat: crit::RepeatMode,
    /// `repeatMode`, as speed compares it.
    pub speed_repeat: RepeatMode,
    /// `ruthlessSupportMode`, `None` for a value PoB does not recognise.
    pub ruthless: Option<RuthlessMode>,
    /// `PvpScaling`.
    pub pvp: PvpScaling,
    /// The inputs hit damage reads.
    pub hit_damage: HitDamageConfig,
    /// `ailmentMode`.
    pub ailment_mode: AilmentMode,
}

impl OffenceConfig {
    /// The config of the inputs `input` gives by name, PoB's `env.configInput`. Every value maps
    /// to a config.
    pub fn from_inputs<'a>(input: impl Fn(&str) -> Option<InputValue<'a>>) -> Self {
        let repeat = input("repeatMode").and_then(InputValue::text);
        let ruthless = match input("ruthlessSupportMode").filter(|value| value.is_truthy()) {
            None => RuthlessMode::from_input(None),
            Some(InputValue::Text(text)) => RuthlessMode::from_input(Some(text)),
            Some(InputValue::Number(_) | InputValue::Boolean(_)) => None,
        };
        let equilibrium = if input("EEIgnoreHitDamage").is_some_and(InputValue::is_truthy) {
            Equilibrium::IgnoresHitDamage
        } else {
            Equilibrium::CountsHitDamage
        };
        let ignore_chance = input("ChanceToIgnoreEnemyPhysicalDamageReductionMode");
        let enemy_resists = DamageTypeMap::from_fn(|kind| match kind {
            DamageType::Physical => None,
            _ => match input(&format!("enemy{kind}Resist")) {
                Some(InputValue::Number(resist)) => Some(resist),
                _ => None,
            },
        });
        Self {
            crit_repeat: crit::RepeatMode::from_input(repeat),
            speed_repeat: RepeatMode::from_input(repeat),
            ruthless,
            pvp: PvpScaling::from_input(input("PvpScaling")),
            ailment_mode: AilmentMode::from_input(input("ailmentMode")),
            hit_damage: HitDamageConfig {
                equilibrium,
                ignore_chance_mode: IgnoreChanceMode::from_input(
                    ignore_chance.and_then(InputValue::text),
                ),
                enemy_resists,
            },
        }
    }
}

/// The env inputs of one calculation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalcEnv {
    /// The buff mode, `EFFECTIVE` outside the calcs tab.
    pub buffs: BuffMode,
    /// The class's id, `env.classId`.
    pub class_id: u32,
    /// `env.enemyLevel`.
    pub enemy_level: f64,
    /// The config the offence stages read.
    pub offence: OffenceConfig,
}

impl CalcEnv {
    /// The env of `build`, resolved as `setup`, on `data`: its saved config inputs over the
    /// config defaults.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data has no maximum enemy level.
    pub fn new(build: &Build, data: &GameData, setup: &Setup<'_>) -> Result<Self, CalcError> {
        let defaults = data.config_defaults();
        let saved = &build.config;
        let input = |name: &str| match saved.inputs.get(name) {
            Some(value) => Some(InputValue::from(value)),
            None => defaults.inputs.get(name).map(InputValue::from),
        };
        let loaded = saved.placeholders.get("enemyLevel");
        let loaded = loaded.or_else(|| defaults.placeholders.get("enemyLevel"));
        let level = EnemyLevel {
            input: match input("enemyLevel") {
                Some(InputValue::Number(level)) => Some(level),
                _ => None,
            },
            placeholder: boss_placeholder(input("enemyIsBoss"), loaded.copied()),
            character: f64::from(build.level.get()),
        };
        Ok(Self {
            buffs: BuffMode::Effective,
            class_id: setup.class().id,
            enemy_level: level.resolve(Tables::new(data).constant("misc", "MaxEnemyLevel")?),
            offence: OffenceConfig::from_inputs(input),
        })
    }
}

/// The enemy level placeholder after the `enemyIsBoss` option applies: the character level's for
/// no or a standard boss, which it leaves unset here, a pinnacle boss's, else the `loaded` one.
fn boss_placeholder(boss: Option<InputValue<'_>>, loaded: Option<f64>) -> Option<f64> {
    match boss.and_then(InputValue::text) {
        Some("None" | "Boss") => None,
        Some("Pinnacle" | "Uber") => Some(PINNACLE_ENEMY_LEVEL),
        _ => loaded,
    }
}

/// What the config tab sets the enemy level from.
#[derive(Clone, Copy, Debug)]
struct EnemyLevel {
    input: Option<f64>,
    placeholder: Option<f64>,
    character: f64,
}

impl EnemyLevel {
    /// The input, else the placeholder, each when positive, else the character level, capped at
    /// `max`.
    fn resolve(self, max: f64) -> f64 {
        let positive = |level: &f64| *level > 0.0;
        let level = self
            .input
            .filter(positive)
            .or(self.placeholder.filter(positive));
        lua::min(max, level.unwrap_or(self.character))
    }
}

/// A Lua number that is a whole number in `u32`, as an id or a list index.
pub(crate) fn whole_u32(x: f64) -> Option<u32> {
    if x.fract() != 0.0 || !(0.0..=f64::from(u32::MAX)).contains(&x) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "x is a whole number in the u32 range, checked above"
    )]
    let whole = x as u32;
    Some(whole)
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn config(inputs: &[(&str, InputValue<'static>)]) -> OffenceConfig {
        OffenceConfig::from_inputs(|name| {
            inputs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| *value)
        })
    }

    fn text(value: &'static str) -> InputValue<'static> {
        InputValue::Text(value)
    }

    #[test]
    fn from_inputs_reads_exactly_the_offence_inputs() {
        let read = RefCell::new(Vec::new());
        OffenceConfig::from_inputs(|name| {
            read.borrow_mut().push(name.to_owned());
            None
        });
        let mut read = read.into_inner();
        read.sort();
        read.dedup();
        let mut listed: Vec<_> = OFFENCE_INPUTS.map(|(name, _)| name.to_owned()).into();
        listed.sort();
        assert_eq!(read, listed);
    }

    #[test]
    fn from_inputs_with_no_input_gives_each_stages_unset_config() {
        let got = config(&[]);
        assert_eq!(got.crit_repeat, crit::RepeatMode::Final);
        assert_eq!(got.speed_repeat, RepeatMode::FinalDps);
        assert_eq!(got.ruthless, Some(RuthlessMode::Average));
        assert_eq!(got.pvp, PvpScaling::Off);
        assert_eq!(got.hit_damage, HitDamageConfig::default());
        assert_eq!(got.ailment_mode, AilmentMode::Average);
    }

    #[test]
    fn ailment_mode_is_crit_only_for_crit() {
        let cases = [
            (text("CRIT"), AilmentMode::Crit),
            (text("AVERAGE"), AilmentMode::Average),
            (text("crit"), AilmentMode::Average),
            (InputValue::Number(1.0), AilmentMode::Average),
        ];
        for (input, want) in cases {
            assert_eq!(
                config(&[("ailmentMode", input)]).ailment_mode,
                want,
                "{input:?}"
            );
        }
    }

    #[test]
    fn repeat_mode_maps_crits_none_and_speeds_none_and_final_separately() {
        let cases = [
            ("None", crit::RepeatMode::None, RepeatMode::FinalDps),
            ("NONE", crit::RepeatMode::Final, RepeatMode::None),
            ("AVERAGE", crit::RepeatMode::Average, RepeatMode::Average),
            ("FINAL", crit::RepeatMode::Final, RepeatMode::Final),
            ("FINAL_DPS", crit::RepeatMode::Final, RepeatMode::FinalDps),
            ("average", crit::RepeatMode::Final, RepeatMode::FinalDps),
        ];
        for (input, crit_repeat, speed_repeat) in cases {
            let got = config(&[("repeatMode", text(input))]);
            assert_eq!(
                (got.crit_repeat, got.speed_repeat),
                (crit_repeat, speed_repeat),
                "{input}"
            );
        }
        let got = config(&[("repeatMode", InputValue::Number(1.0))]);
        assert_eq!(
            (got.crit_repeat, got.speed_repeat),
            (crit::RepeatMode::Final, RepeatMode::FinalDps)
        );
    }

    #[test]
    fn ruthless_mode_defaults_unless_set_and_rejects_values_pob_does_not_compare() {
        let cases = [
            (text("MAX"), Some(RuthlessMode::Max)),
            (text("AVERAGE"), Some(RuthlessMode::Average)),
            (text("max"), None),
            (InputValue::Boolean(false), Some(RuthlessMode::Average)),
            (InputValue::Boolean(true), None),
            (InputValue::Number(0.0), None),
        ];
        for (input, want) in cases {
            let got = config(&[("ruthlessSupportMode", input)]);
            assert_eq!(got.ruthless, want, "{input:?}");
        }
    }

    #[test]
    fn pvp_and_equilibrium_are_on_for_any_value_but_false() {
        let (on, off) = (PvpScaling::On, PvpScaling::Off);
        let (ignores, counts) = (Equilibrium::IgnoresHitDamage, Equilibrium::CountsHitDamage);
        let cases = [
            (InputValue::Boolean(false), off, counts),
            (InputValue::Boolean(true), on, ignores),
            (InputValue::Number(0.0), on, ignores),
            (text(""), on, ignores),
        ];
        for (input, pvp, equilibrium) in cases {
            let got = config(&[("PvpScaling", input), ("EEIgnoreHitDamage", input)]);
            assert_eq!((got.pvp, got.hit_damage.equilibrium), (pvp, equilibrium));
        }
    }

    #[test]
    fn hit_damage_reads_the_ignore_mode_and_numeric_elemental_and_chaos_resists() {
        let got = config(&[
            (
                "ChanceToIgnoreEnemyPhysicalDamageReductionMode",
                text("MAX"),
            ),
            ("enemyFireResist", InputValue::Number(-50.0)),
            ("enemyColdResist", text("20")),
            ("enemyChaosResist", InputValue::Number(0.0)),
            ("enemyPhysicalResist", InputValue::Number(10.0)),
        ]);
        let hit = got.hit_damage;
        assert_eq!(hit.ignore_chance_mode, IgnoreChanceMode::Max);
        let resists = DamageType::ALL.map(|kind| hit.enemy_resists[kind]);
        assert_eq!(resists, [None, None, None, Some(-50.0), Some(0.0)]);
        let mode = config(&[(
            "ChanceToIgnoreEnemyPhysicalDamageReductionMode",
            InputValue::Boolean(true),
        )]);
        assert_eq!(
            mode.hit_damage.ignore_chance_mode,
            IgnoreChanceMode::Average
        );
    }

    #[test]
    fn boss_placeholder_is_unset_below_pinnacle_82_for_pinnacles_else_the_loaded_one() {
        let cases = [
            (Some(text("None")), None),
            (Some(text("Boss")), None),
            (Some(text("Pinnacle")), Some(82.0)),
            (Some(text("Uber")), Some(82.0)),
            (Some(text("pinnacle")), Some(60.0)),
            (None, Some(60.0)),
        ];
        for (boss, want) in cases {
            assert_eq!(boss_placeholder(boss, Some(60.0)), want, "{boss:?}");
        }
    }

    #[test]
    fn enemy_level_is_the_positive_input_else_placeholder_else_character_capped() {
        let cases = [
            (Some(70.0), Some(82.0), 50.0, 70.0),
            (Some(90.0), None, 50.0, 85.0),
            (Some(0.0), Some(82.0), 50.0, 82.0),
            (Some(-1.0), None, 50.0, 50.0),
            (None, Some(0.0), 50.0, 50.0),
            (Some(f64::NAN), Some(60.0), 50.0, 60.0),
            (None, None, 100.0, 85.0),
        ];
        for (input, placeholder, character, want) in cases {
            let level = EnemyLevel {
                input,
                placeholder,
                character,
            };
            assert_eq!(level.resolve(85.0), want, "{level:?}");
        }
    }

    #[test]
    fn whole_u32_takes_whole_numbers_in_u32_only() {
        let cases = [
            (82.0, Some(82)),
            (f64::from(u32::MAX), Some(u32::MAX)),
            (70.5, None),
            (-1.0, None),
            (f64::NAN, None),
        ];
        for (x, want) in cases {
            assert_eq!(whole_u32(x), want, "{x}");
        }
    }
}

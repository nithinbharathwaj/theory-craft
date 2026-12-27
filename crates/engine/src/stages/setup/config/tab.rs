//! The config tab as `ConfigTab:BuildModList` leaves it: which options apply, with what value,
//! and the enemy level.

// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:CreateConfigSet, Load,
// UpdateLevel, BuildModList; src/Modules/ConfigOptions.lua enemyIsBoss § placeholders;
// src/Modules/CalcSetup.lua calcs.initEnv § enemyLevel (line 891) @ 868135ae

use std::collections::{BTreeMap, BTreeSet};

use tc_build::{Build, ConfigSet, ConfigValue};
use tc_core::RequestBudget;
use tc_core::budget::Counter;
use tc_core::calc::pob_math::helpers::round;
use tc_core::calc::pob_math::lua;
use tc_data::{ConfigDefaults, ConfigEntry, ConfigInput, ConfigOption, Control, GameData};

use super::super::tables::Tables;
use super::rules::{DirectRead, Reacts};
use crate::CalcError;

/// The option whose value sets the enemy's boss placeholders.
pub(super) const BOSS_OPTION: &str = "enemyIsBoss";

pub(super) const BOSS_PRESETS: [&str; 3] = ["None", "Boss", "Pinnacle"];

/// The option whose boss skill sets the enemy's damage placeholders from `data.bossSkills`.
const BOSS_SKILLS_OPTION: &str = "presetBossSkills";

/// The option that sets the enemy level.
pub(super) const LEVEL_OPTION: &str = "enemyLevel";
const DISTANCE_OPTION: &str = "enemyDistance";

/// The level a Guardian/Pinnacle or Uber boss is at least at.
const PINNACLE_LEVEL: u32 = 82;

/// An option that applies, and the value `BuildModList` passes its `apply`.
#[derive(Clone, Debug)]
pub(in crate::stages) struct Applied<'d> {
    pub(in crate::stages) option: &'d ConfigOption,
    pub(in crate::stages) value: ConfigInput,
}

/// The options that apply, in order, setting the boss placeholders on the way as
/// `BuildModList` does.
fn walk<'d>(
    options: &[&'d ConfigOption],
    set: &mut Set<'_>,
    boss: &mut Boss<'_>,
) -> Result<Vec<Applied<'d>>, CalcError> {
    let mut applied = Vec::new();
    for option in options.iter().copied() {
        let Some(value) = set.applying_value(option) else {
            continue;
        };
        if &*option.var == BOSS_OPTION {
            boss.set_placeholders(&value, set)?;
        }
        if &*option.var == BOSS_SKILLS_OPTION
            && !matches!(&value, ConfigInput::Text(skill) if &**skill == "None")
        {
            set.unknown(
                &[
                    &DAMAGES[..],
                    &["enemyChaosDamage", "enemyPhysicalOverwhelm"],
                    &PENS,
                    &["enemySpeed", "enemyCritChance"],
                ]
                .concat(),
            );
            set.unknown_inputs
                .extend(set.vars.get("enemyDamageType").copied());
        }
        applied.push(Applied { option, value });
    }
    Ok(applied)
}

/// The applying options in PoB's order, the enemy level, and whether the build sets an input the
/// engine does not read.
#[derive(Clone, Debug)]
pub(in crate::stages) struct ConfigTab<'d> {
    applied: Box<[Applied<'d>]>,
    enemy_level: u32,
    unread: bool,
    set: Set<'d>,
}

impl<'d> ConfigTab<'d> {
    /// The config tab of `build` on `data`.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the constants lack the maximum enemy level or a monster
    /// table entry the boss placeholders read; [`CalcError::BudgetExceeded`].
    pub(in crate::stages) fn new(
        build: &Build,
        data: &'d GameData,
        budget: &mut RequestBudget,
    ) -> Result<Self, CalcError> {
        let (entries, saved, level) = (data.config_options(), &build.config, build.level.get());
        let (snapshot, tables) = (data.config_defaults(), Tables::new(data));
        let saved_len = saved.inputs.len().saturating_add(saved.placeholders.len());
        budget.charge_iter(Counter::Iterations, entries.len().saturating_mul(2))?;
        budget.charge_iter(Counter::Iterations, saved_len)?;
        let options: Vec<&'d ConfigOption> = entries
            .iter()
            .filter_map(|entry| match entry {
                ConfigEntry::Option(option) => Some(&**option),
                ConfigEntry::Section(_) | ConfigEntry::Label(_) => None,
            })
            .collect();
        let max = tables.constant("misc", "MaxEnemyLevel")?;
        let mut boss = Boss {
            level,
            max,
            snapshot,
            tables,
            unsupported: false,
        };
        let mut set = Set::new(&options, saved);
        let applied = walk(&options, &mut set, &mut boss)?;
        let enemy_level = set.enemy_level(level, max);
        let unread = enemy_level.is_none()
            || boss.unsupported
            || set.unread_differs(&options, saved, tables)?;
        Ok(Self {
            applied: applied.into(),
            enemy_level: enemy_level.unwrap_or(PINNACLE_LEVEL),
            unread,
            set,
        })
    }

    pub(in crate::stages) fn applied(&self) -> &[Applied<'d>] {
        &self.applied
    }

    /// PoB's `configTab.enemyLevel`.
    pub(in crate::stages) fn enemy_level(&self) -> u32 {
        self.enemy_level
    }

    pub(in crate::stages) fn enemy_distance(&self) -> Option<f64> {
        let placeholder = || self.set.placeholders.get(DISTANCE_OPTION).copied();
        match self.set.inputs.get(DISTANCE_OPTION) {
            Some(ConfigInput::Number(distance)) => Some(*distance),
            Some(value) if Reacts::reads_number(value) => placeholder(),
            None => placeholder(),
            Some(_) => None,
        }
    }

    /// Whether the build sets an input no stage reads or one the engine cannot apply.
    pub(in crate::stages) fn unread(&self) -> bool {
        self.unread
    }

    pub(super) fn defaults(&self) -> &BTreeMap<&'d str, ConfigInput> {
        &self.set.defaults
    }

    pub(super) fn placeholders(&self) -> &BTreeMap<&'d str, f64> {
        &self.set.placeholders
    }

    pub(super) fn unknown_placeholders(&self) -> &BTreeSet<&'d str> {
        &self.set.unknown
    }

    pub(super) fn unknown_inputs(&self) -> &BTreeSet<&'d str> {
        &self.set.unknown_inputs
    }
}

/// A config set's inputs and placeholders, by option variable.
#[derive(Clone, Debug)]
struct Set<'d> {
    vars: BTreeSet<&'d str>,
    defaults: BTreeMap<&'d str, ConfigInput>,
    inputs: BTreeMap<&'d str, ConfigInput>,
    placeholders: BTreeMap<&'d str, f64>,
    unknown: BTreeSet<&'d str>,
    unknown_inputs: BTreeSet<&'d str>,
}

impl<'d> Set<'d> {
    /// The set `CreateConfigSet` makes, then the saved inputs and numeric placeholders, as
    /// `Load` reads them. A later option sharing a variable sets its default again, even to nil.
    fn new(options: &[&'d ConfigOption], saved: &ConfigSet) -> Self {
        let mut defaults = BTreeMap::new();
        let mut placeholders = BTreeMap::new();
        for option in options {
            let var = &*option.var;
            replace(&mut defaults, var, default_input(option));
            let placeholder = match option.default_placeholder {
                Some(ConfigInput::Number(number)) => Some(number),
                _ => None,
            };
            replace(&mut placeholders, var, placeholder);
        }
        let vars: BTreeSet<&'d str> = options.iter().map(|option| &*option.var).collect();
        let mut inputs = defaults.clone();
        for (name, value) in &saved.inputs {
            if let Some(&var) = vars.get(name.as_str()) {
                inputs.insert(var, input(value));
            }
        }
        for (name, value) in &saved.placeholders {
            if let Some(&var) = vars.get(name.as_str()) {
                placeholders.insert(var, *value);
            }
        }
        Self {
            vars,
            defaults,
            inputs,
            placeholders,
            unknown: BTreeSet::new(),
            unknown_inputs: BTreeSet::new(),
        }
    }

    /// Whether a saved input changes a result the engine does not model: a calc module's direct
    /// read reacts to it, or no option applies it and it differs from its default.
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the constants lack a limit a direct read compares with.
    fn unread_differs(
        &self,
        options: &[&ConfigOption],
        saved: &ConfigSet,
        tables: Tables<'_>,
    ) -> Result<bool, CalcError> {
        let applied = |name: &str| {
            options
                .iter()
                .any(|option| &*option.var == name && option.apply.is_some())
        };
        for (name, value) in &saved.inputs {
            let (value, default) = (input(value), self.defaults.get(name.as_str()));
            let set = |value: Option<&ConfigInput>| value.is_some_and(truthy);
            let unread = match DirectRead::of(name).map(DirectRead::reacts) {
                Some(Reacts::Engine | Reacts::Breakdown) => false,
                Some(Reacts::Number) => !Reacts::reads_number(&value),
                Some(Reacts::Set) => set(Some(&value)) != set(default),
                Some(Reacts::Above(limit)) => match value {
                    ConfigInput::Number(number) => number > tables.constant("misc", limit)?,
                    ConfigInput::Text(_) | ConfigInput::Boolean(_) => false,
                },
                Some(Reacts::Differs) => default != Some(&value),
                None => !applied(name) && default != Some(&value),
            };
            if unread {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The value `BuildModList` applies `option` with, if it applies: a set check box's `true`;
    /// a number's input, else its placeholder, unless zero for a count; a list or text input.
    fn applying_value(&self, option: &ConfigOption) -> Option<ConfigInput> {
        option.apply.as_ref()?;
        let input = self.inputs.get(&*option.var).filter(|value| truthy(value));
        match option.control {
            Control::Check => input.map(|_| ConfigInput::Boolean(true)),
            Control::Count | Control::CountAllowZero | Control::Integer | Control::Float => {
                let count = matches!(option.control, Control::Count);
                let applies = |value: &ConfigInput| !count || !is_zero(value);
                input.filter(|value| applies(value)).cloned().or_else(|| {
                    let placeholder = self.placeholders.get(&*option.var).copied();
                    placeholder
                        .map(ConfigInput::Number)
                        .filter(|value| applies(value))
                })
            }
            Control::List { .. } | Control::Text { .. } => input.cloned(),
        }
    }

    /// `UpdateLevel`'s level, as `initEnv` takes it: a positive input, else a positive
    /// placeholder, else the character's level, at most `max`; `None` when it is not a whole
    /// number, which indexes no monster table.
    fn enemy_level(&self, level: u8, max: f64) -> Option<u32> {
        whole(self.level_value(level, max))
    }

    fn level_value(&self, level: u8, max: f64) -> f64 {
        let positive = |value: Option<f64>| value.filter(|value| *value > 0.0);
        let input = match self.inputs.get(LEVEL_OPTION) {
            Some(ConfigInput::Number(number)) => Some(*number),
            _ => None,
        };
        let chosen = positive(input)
            .or_else(|| positive(self.placeholders.get(LEVEL_OPTION).copied()))
            .unwrap_or(f64::from(level));
        lua::min(max, chosen)
    }

    /// `SetPlaceholder(value, true)`: a placeholder that is no number clears the set's.
    fn set_placeholder(&mut self, var: &str, value: Option<f64>) {
        let Some(&var) = self.vars.get(var) else {
            return;
        };
        self.unknown.remove(var);
        replace(&mut self.placeholders, var, value);
    }

    fn unknown(&mut self, vars: &[&str]) {
        for &var in vars {
            if let Some(&var) = self.vars.get(var) {
                self.unknown.insert(var);
            }
        }
    }
}

struct Preset {
    resist: Option<f64>,
    pinnacle: bool,
    dps_mult: &'static str,
    pen: Option<&'static str>,
    chaos_divisor: f64,
}

impl Preset {
    fn of(value: &str) -> Option<Self> {
        let (resist, pinnacle, dps_mult, pen, chaos_divisor) = match value {
            "None" => (None, false, "normalEnemyDPSMult", None, 2.5),
            "Boss" => (Some(30.0), false, "stdBossDPSMult", None, 2.5),
            "Pinnacle" => (
                Some(50.0),
                true,
                "pinnacleBossDPSMult",
                Some("pinnacleBossPen"),
                2.5,
            ),
            "Uber" => (
                Some(50.0),
                true,
                "uberBossDPSMult",
                Some("uberBossPen"),
                4.0,
            ),
            _ => return None,
        };
        Some(Self {
            resist,
            pinnacle,
            dps_mult,
            pen,
            chaos_divisor,
        })
    }
}

const DAMAGES: [&str; 4] = [
    "enemyPhysicalDamage",
    "enemyLightningDamage",
    "enemyColdDamage",
    "enemyFireDamage",
];
const PENS: [&str; 3] = ["enemyLightningPen", "enemyColdPen", "enemyFirePen"];
const DEFENCES: [&str; 2] = ["enemyArmour", "enemyEvasion"];

/// The placeholders `enemyIsBoss` sets for the options after it.
struct Boss<'s> {
    level: u8,
    max: f64,
    snapshot: &'s ConfigDefaults,
    tables: Tables<'s>,
    unsupported: bool,
}

impl Boss<'_> {
    fn set_placeholders(
        &mut self,
        value: &ConfigInput,
        set: &mut Set<'_>,
    ) -> Result<(), CalcError> {
        let crit_damage = self
            .tables
            .constant("monsterConstants", "base_critical_hit_damage_bonus")?;
        set.set_placeholder("enemySpeed", Some(700.0));
        set.set_placeholder("enemyCritChance", Some(5.0));
        set.set_placeholder("enemyCritDamage", Some(crit_damage));
        let ConfigInput::Text(name) = value else {
            return Ok(());
        };
        let Some(preset) = Preset::of(name) else {
            return Ok(());
        };
        for var in ["enemyLightningResist", "enemyColdResist", "enemyFireResist"] {
            set.set_placeholder(var, preset.resist);
        }
        set.set_placeholder("enemyChaosResist", preset.resist.map(|_| 0.0));
        let level = if preset.pinnacle {
            f64::from(PINNACLE_LEVEL)
        } else {
            f64::from(self.level)
        };
        set.set_placeholder(LEVEL_OPTION, Some(level));
        match preset.pen {
            Some(pen) => {
                let pen = self.tables.constant("misc", pen)?;
                for var in PENS {
                    set.set_placeholder(var, Some(pen));
                }
            }
            None => {
                for var in PENS.iter().chain(&["enemyPhysicalOverwhelm"]) {
                    set.set_placeholder(var, None);
                }
            }
        }
        let level = set.level_value(self.level, self.max);
        let level = if preset.pinnacle {
            lua::max(level, f64::from(PINNACLE_LEVEL))
        } else {
            level
        };
        let Some(level) = whole(level) else {
            self.unsupported = true;
            set.unknown(&[&DAMAGES[..], &["enemyChaosDamage"], &DEFENCES].concat());
            return Ok(());
        };
        let mult = self.tables.constant("misc", preset.dps_mult)?;
        let damage = round(self.tables.entry("monsterDamageTable", level)? * 1.5 * mult);
        for var in DAMAGES {
            set.set_placeholder(var, Some(damage));
        }
        set.set_placeholder(
            "enemyChaosDamage",
            Some(round(damage / preset.chaos_divisor)),
        );
        let defences = if preset.pinnacle {
            self.pinnacle_defences(name, level)
        } else {
            Some([
                self.tables.entry("monsterArmourTable", level)?,
                self.tables.entry("monsterEvasionTable", level)?,
            ])
        };
        let Some([armour, evasion]) = defences else {
            self.unsupported = true;
            set.unknown(&DEFENCES);
            return Ok(());
        };
        set.set_placeholder("enemyArmour", Some(armour));
        set.set_placeholder("enemyEvasion", Some(evasion));
        Ok(())
    }

    /// A pinnacle boss's armour and evasion scale the monster tables by the bosses' means
    /// (`data.bossStats`), which the data lacks: only a Guardian/Pinnacle boss's at the
    /// snapshot's enemy level are known, from the snapshot's placeholders.
    fn pinnacle_defences(&self, preset: &str, level: u32) -> Option<[f64; 2]> {
        let snapshot = self.snapshot;
        if preset != "Pinnacle" || level != snapshot.enemy_level {
            return None;
        }
        let placeholder = |var: &str| snapshot.placeholders.get(var).copied();
        Some([placeholder("enemyArmour")?, placeholder("enemyEvasion")?])
    }
}

/// The input a new set holds for `option`: its default list item, else its default state.
fn default_input(option: &ConfigOption) -> Option<ConfigInput> {
    match &option.control {
        Control::List {
            items,
            default_index: Some(index),
        } => usize::try_from(*index)
            .ok()
            .and_then(|index| items.get(index.checked_sub(1)?))
            .map(|item| item.value.clone()),
        _ => option.default_state.clone(),
    }
}

/// Sets `var` to `value`, or removes it for nil.
fn replace<'d, T>(map: &mut BTreeMap<&'d str, T>, var: &'d str, value: Option<T>) {
    match value {
        Some(value) => map.insert(var, value),
        None => map.remove(var),
    };
}

pub(super) fn input(value: &ConfigValue) -> ConfigInput {
    match value {
        ConfigValue::Number(number) => ConfigInput::Number(*number),
        ConfigValue::Text(text) => ConfigInput::Text(text.as_str().into()),
        ConfigValue::Boolean(flag) => ConfigInput::Boolean(*flag),
    }
}

/// Lua's truth: everything but `false` (nil is absent).
fn truthy(value: &ConfigInput) -> bool {
    !matches!(value, ConfigInput::Boolean(false))
}

/// Lua's `value == 0`.
fn is_zero(value: &ConfigInput) -> bool {
    matches!(value, ConfigInput::Number(number) if number.abs().total_cmp(&0.0).is_eq())
}

/// `value` as a level, if it is a whole number from 1 to 255.
fn whole(value: f64) -> Option<u32> {
    (1..=u32::from(u8::MAX)).find(|&n| f64::from(n).total_cmp(&value).is_eq())
}

#[cfg(test)]
mod tests {
    use tc_build::Limits;

    use super::*;
    use crate::test_data::DATA;

    fn tab_distance(config: &str) -> Option<f64> {
        let xml = format!(
            r#"<PathOfBuilding2><Build level="1" targetVersion="0_1"/><Tree activeSpec="1"><Spec treeVersion="1_0" classInternalId="1" ascendancyInternalId="" nodes=""/></Tree><Config activeConfigSet="1"><ConfigSet id="1">{config}</ConfigSet></Config></PathOfBuilding2>"#
        );
        let mut budget = RequestBudget::default();
        let build = Build::from_xml(xml.as_bytes(), &Limits::default(), &mut budget).unwrap();
        ConfigTab::new(&build, &DATA, &mut budget)
            .unwrap()
            .enemy_distance()
    }

    #[test]
    fn enemy_distance_is_the_number_input_else_the_placeholder() {
        let placeholder = r#"<Placeholder name="enemyDistance" number="35"/>"#;
        for (config, want) in [
            (String::new(), Some(20.0)),
            (placeholder.to_owned(), Some(35.0)),
            (
                format!(r#"<Input name="enemyDistance" number="45"/>{placeholder}"#),
                Some(45.0),
            ),
            (
                r#"<Input name="enemyDistance" number="0"/>"#.to_owned(),
                Some(0.0),
            ),
            (
                format!(r#"<Input name="enemyDistance" boolean="false"/>{placeholder}"#),
                Some(35.0),
            ),
            (
                r#"<Input name="enemyDistance" string="far"/>"#.to_owned(),
                None,
            ),
            (
                format!(r#"<Input name="enemyDistance" boolean="true"/>{placeholder}"#),
                None,
            ),
        ] {
            assert_eq!(tab_distance(&config), want, "{config}");
        }
    }
}

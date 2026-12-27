// Behaviour reference: src/Classes/ConfigTab.lua ConfigTabClass:ConfigTab § defaultState,
// GetDefaultState, Load @ 868135ae

use std::collections::BTreeMap;

use tc_core::{ModSource, RequestBudget};

use tc_build::ConfigSet;
use tc_core::model::SkillTypeId;
use tc_data::{ConfigDefaults, ConfigEntry, ConfigInput, ConfigOption, Control};

use super::quest_lines;
use super::rules::{Choice, DirectRead, Effect, Reacts, Rule, Values};
use crate::{CalcError, StageId};

use super::tab::{BOSS_OPTION, BOSS_PRESETS, ConfigTab, LEVEL_OPTION, input};

/// A build's config tab after `BuildModList`, and the skill types its active skills have.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConfigState {
    /// The inputs of the active set: each option's default, then the saved inputs, by name.
    pub inputs: BTreeMap<Box<str>, ConfigInput>,
    /// What `GetDefaultState` returns for each option variable; a variable it returns nil for
    /// is absent, as are the [`unknown_placeholders`](Self::unknown_placeholders).
    pub placeholders: BTreeMap<Box<str>, ConfigInput>,
    /// The variables whose placeholder PoB sets from data the engine lacks, ascending.
    pub unknown_placeholders: Box<[Box<str>]>,
    /// The inputs PoB sets from data the engine lacks, ascending; they are not in
    /// [`inputs`](Self::inputs).
    pub unknown_inputs: Box<[Box<str>]>,
    /// How much of each option variable the engine applies.
    pub modelled: BTreeMap<Box<str>, Coverage>,
    /// The skill types of the player's active skills, ascending.
    pub skill_types: Box<[SkillTypeId]>,
}

/// How much of an option variable the engine applies.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Coverage {
    /// Every value.
    Full,
    /// Some values: these, when they are known.
    Partial(Option<Box<[ConfigInput]>>),
    /// No value but the default.
    Missing,
}

impl Coverage {
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Missing, _) | (_, Self::Missing) => Self::Missing,
            (Self::Full, other) | (other, Self::Full) => other,
            (Self::Partial(_), Self::Partial(_)) => Self::Partial(None),
        }
    }
}

impl ConfigTab<'_> {
    pub(in crate::stages) fn state(
        &self,
        entries: &[ConfigEntry],
        saved: &ConfigSet,
        snapshot: &ConfigDefaults,
        source: &dyn ModSource,
        budget: &mut RequestBudget,
        skill_types: impl IntoIterator<Item = SkillTypeId>,
    ) -> Result<ConfigState, CalcError> {
        let mut known = |line: &str| match source.parse(line, budget) {
            Ok(answer) => Ok(answer.is_some()),
            Err(tc_core::Error::BudgetExceeded(exceeded)) => {
                Err(CalcError::BudgetExceeded(exceeded))
            }
            Err(source) => Err(CalcError::ModSource {
                stage: StageId::new("setup.config"),
                source,
            }),
        };
        let options: Vec<&ConfigOption> = entries
            .iter()
            .filter_map(|entry| match entry {
                ConfigEntry::Option(option) => Some(&**option),
                ConfigEntry::Section(_) | ConfigEntry::Label(_) => None,
            })
            .collect();
        let mut inputs: BTreeMap<Box<str>, ConfigInput> = self
            .defaults()
            .iter()
            .map(|(&var, value)| (var.into(), value.clone()))
            .collect();
        inputs.extend(
            saved
                .inputs
                .iter()
                .map(|(name, value)| (name.as_str().into(), input(value))),
        );
        let unknown_inputs = self.unknown_inputs();
        inputs.retain(|name, _| !unknown_inputs.contains(&**name));
        let mut defaults: BTreeMap<&str, Option<ConfigInput>> = BTreeMap::new();
        let mut covered: BTreeMap<&str, Coverage> = BTreeMap::new();
        for option in &options {
            defaults.insert(&option.var, default_state(option));
            let coverage = covered.remove(&*option.var).unwrap_or(Coverage::Full);
            let applies = option_coverage(option, snapshot, &mut known)?;
            covered.insert(&option.var, coverage.and(applies));
        }
        let unknown = self.unknown_placeholders();
        let placeholders = defaults
            .into_iter()
            .filter(|(var, _)| !unknown.contains(var))
            .filter_map(|(var, default)| {
                let placeholder = self.placeholders().get(var).copied();
                let value = placeholder
                    .map(ConfigInput::Number)
                    .or(default)
                    .or_else(|| type_default(inputs.get(var)?))?;
                Some((var.into(), value))
            })
            .collect();
        let applied = |var: &str| options.iter().any(|o| &*o.var == var && o.apply.is_some());
        let presets = BOSS_PRESETS.map(|preset| ConfigInput::Text(preset.into()));
        let modelled = covered
            .into_iter()
            .map(|(var, coverage)| {
                let coverage = coverage.and(read_coverage(var, applied(var)));
                let coverage = match var {
                    BOSS_OPTION => coverage.and(Coverage::Partial(Some(presets.clone().into()))),
                    LEVEL_OPTION => coverage.and(Coverage::Partial(None)),
                    _ => coverage,
                };
                (var.into(), coverage)
            })
            .collect();
        let mut skill_types: Vec<SkillTypeId> = skill_types.into_iter().collect();
        skill_types.sort_unstable();
        skill_types.dedup();
        Ok(ConfigState {
            inputs,
            placeholders,
            unknown_placeholders: unknown.iter().map(|&var| var.into()).collect(),
            unknown_inputs: unknown_inputs.iter().map(|&var| var.into()).collect(),
            modelled,
            skill_types: skill_types.into(),
        })
    }
}

fn default_state(option: &ConfigOption) -> Option<ConfigInput> {
    let or = |value: ConfigInput| Some(option.default_state.clone().unwrap_or(value));
    match &option.control {
        Control::Check => or(ConfigInput::Boolean(false)),
        Control::Count | Control::CountAllowZero | Control::Integer | Control::Float => {
            or(ConfigInput::Number(0.0))
        }
        Control::List {
            items,
            default_index,
        } => usize::try_from(default_index.unwrap_or(1))
            .ok()
            .and_then(|index| items.get(index.checked_sub(1)?))
            .map(|item| item.value.clone()),
        Control::Text { .. } => or(ConfigInput::Text("".into())),
    }
}

fn type_default(input: &ConfigInput) -> Option<ConfigInput> {
    Some(match input {
        ConfigInput::Number(_) => ConfigInput::Number(0.0),
        ConfigInput::Boolean(_) => ConfigInput::Boolean(false),
        ConfigInput::Text(_) => ConfigInput::Text("".into()),
    })
}

fn option_coverage(
    option: &ConfigOption,
    snapshot: &ConfigDefaults,
    known: &mut dyn FnMut(&str) -> Result<bool, CalcError>,
) -> Result<Coverage, CalcError> {
    if option.apply.is_none() {
        return Ok(Coverage::Full);
    }
    Ok(match Effect::of(option) {
        Some(Effect::Mods(rule)) => rule_coverage(option, &rule),
        Some(Effect::QuestStat) => {
            let source = format!("Quest:{}", option.label.as_deref().unwrap_or_default());
            let known = snapshot.player.iter().any(|modifier| {
                modifier
                    .source
                    .as_ref()
                    .is_some_and(|from| from.as_str() == source)
            });
            if known {
                Coverage::Full
            } else {
                Coverage::Missing
            }
        }
        Some(Effect::QuestChoice) => {
            let Control::List { items, .. } = &option.control else {
                return Ok(Coverage::Missing);
            };
            let mut covered = Vec::new();
            for item in items.iter() {
                let ConfigInput::Text(text) = &item.value else {
                    continue;
                };
                let mut all = true;
                for line in quest_lines(text) {
                    all &= &**text == "None" || known(&line)?;
                }
                if all {
                    covered.push(item.value.clone());
                }
            }
            covered_items(items.len(), covered)
        }
        None => Coverage::Missing,
    })
}

fn covered_items(items: usize, covered: Vec<ConfigInput>) -> Coverage {
    if covered.len() == items {
        Coverage::Full
    } else if covered.is_empty() {
        Coverage::Missing
    } else {
        Coverage::Partial(Some(covered.into()))
    }
}

fn rule_coverage(option: &ConfigOption, rule: &Rule) -> Coverage {
    let some = |values: Vec<ConfigInput>| {
        if values.is_empty() {
            Coverage::Missing
        } else {
            Coverage::Partial(Some(values.into()))
        }
    };
    match (&option.control, rule.values) {
        (Control::List { items, .. }, _) => {
            let values: Vec<ConfigInput> = items
                .iter()
                .map(|item| item.value.clone())
                .filter(|value| rule.covers(value))
                .collect();
            covered_items(items.len(), values)
        }
        (Control::Check, _) if rule.covers(&ConfigInput::Boolean(true)) => Coverage::Full,
        (Control::Check, _) => Coverage::Missing,
        (_, Values::Only(choices)) => some(choices.iter().map(|&choice| choice.into()).collect()),
        (_, Values::Any | Values::OrBoolean) => {
            let sample = match option.control {
                Control::Text { .. } => ConfigInput::Text("".into()),
                _ => ConfigInput::Number(0.0),
            };
            if rule.covers(&sample) {
                Coverage::Full
            } else {
                Coverage::Missing
            }
        }
    }
}

fn read_coverage(var: &str, applied: bool) -> Coverage {
    match DirectRead::of(var).map(DirectRead::reacts) {
        Some(Reacts::Engine | Reacts::Breakdown) => Coverage::Full,
        Some(Reacts::Number) if Reacts::reads_number(&ConfigInput::Number(0.0)) => Coverage::Full,
        Some(Reacts::Number) => Coverage::Missing,
        Some(Reacts::Above(_)) => Coverage::Partial(None),
        Some(Reacts::Set | Reacts::Differs) if applied => Coverage::Partial(None),
        None if applied => Coverage::Full,
        Some(Reacts::Set | Reacts::Differs) | None => Coverage::Missing,
    }
}

impl From<Choice> for ConfigInput {
    fn from(choice: Choice) -> Self {
        match choice {
            Choice::Text(text) => Self::Text(text.into()),
            Choice::Number(number) => Self::Number(number),
        }
    }
}

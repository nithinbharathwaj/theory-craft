//! What each modelled config option's `apply` adds, as data: per option, the mods it adds for a
//! value, with how each mod's value and source follow from it.

// Behaviour reference: src/Modules/ConfigOptions.lua configSettings § apply functions,
// addQuestModsRewardsConfigOptions (lines 41-104) @ 868135ae

use tc_core::calc::pob_math::lua::{self, tostring};
use tc_core::model::{
    ActorLink, ConditionTag, LuaTable, ModKind, ModValue, Modifier, NameMatch, Number, OneOrList,
    OutputName, SkillIdTag, SkillNameTag, SkillTypeId, StatAmount, StatThresholdTag, TableKey,
    TagKind, VarId,
};
use tc_data::{ConfigInput, ConfigOption};

use super::super::new_mod::{
    NewMod, actor_condition, condition, multiplier, not_condition, raw, skill_type, text,
};
use super::super::tables::Tables;
use super::options::{DIRECT_READS, RULES};
use super::shapes;
use crate::{ActorRef, CalcError};

/// The site of the generated quest options that add their tooltip's stat lines.
const QUEST_STAT_SITE: &str = "Modules/ConfigOptions.lua:82";
/// The site of the generated quest options that add the chosen list item's lines.
const QUEST_CHOICE_SITE: &str = "Modules/ConfigOptions.lua:98";

/// What an option's `apply` does, by the function the data names.
#[derive(Clone, Copy, Debug)]
pub(in crate::stages) enum Effect {
    /// Adds the mods of a [`Rule`].
    Mods(Rule),
    /// Adds the quest's fixed reward, sourced `Quest:<label>`: the mods PoB parses from its stat
    /// lines, as the default config's snapshot holds them.
    QuestStat,
    /// Adds the mods of the chosen item's lines unless it is `None`, sourced `Quest:<label>`.
    QuestChoice,
}

impl Effect {
    /// The effect of `option`'s `apply`, if the engine models it.
    pub(in crate::stages) fn of(option: &ConfigOption) -> Option<Self> {
        let apply = option.apply.as_ref()?;
        match &*apply.site {
            QUEST_STAT_SITE => return Some(Self::QuestStat),
            QUEST_CHOICE_SITE => return Some(Self::QuestChoice),
            _ => {}
        }
        let name = apply
            .key
            .strip_prefix("configOption:")?
            .strip_suffix("/apply")?;
        RULES
            .iter()
            .find(|rule| rule.var == name)
            .copied()
            .or_else(|| shapes::rule(name))
            .map(Self::Mods)
    }
}

/// The mods one option's `apply` adds, in order: those it always adds, then each group whose
/// condition holds; and the values the rule covers.
#[derive(Clone, Copy, Debug)]
pub(in crate::stages) struct Rule {
    pub(super) var: &'static str,
    pub(super) values: Values,
    pub(super) always: Always,
    pub(super) groups: &'static [Group],
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Always {
    Mods(&'static [Spec]),
    Each(&'static [&'static str], Spec),
}

impl Always {
    fn specs(self) -> impl Iterator<Item = Spec> {
        let (mods, each) = match self {
            Self::Mods(mods) => (mods, None),
            Self::Each(names, like) => (&[][..], Some((names, like))),
        };
        let named = each
            .into_iter()
            .flat_map(|(names, like)| names.iter().map(move |&name| Spec { name, ..like }));
        mods.iter().copied().chain(named)
    }
}

/// The values a rule covers.
#[derive(Clone, Copy, Debug)]
pub(super) enum Values {
    /// Every value its mods can read.
    Any,
    /// Only these; the others need data the engine lacks.
    Only(&'static [Choice]),
    /// As `Any`, and a boolean saved before the option took a number reads as 1 or 0.
    OrBoolean,
}

/// Mods added when a condition on the value holds.
#[derive(Debug)]
pub(super) struct Group {
    pub(super) when: When,
    pub(super) mods: &'static [Spec],
}

#[derive(Clone, Copy, Debug)]
pub(super) enum When {
    Is(Choice),
    In(&'static [Choice]),
    Below(f64),
    Above(f64),
}

/// A list item's value.
#[derive(Clone, Copy, Debug)]
pub(super) enum Choice {
    Text(&'static str),
    Number(f64),
}

/// One mod: `NewMod(name, kind, value, source, tags...)` on a side's mod list.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spec {
    pub(super) side: ActorRef,
    pub(super) name: &'static str,
    pub(super) kind: ModKind,
    pub(super) value: Val,
    pub(super) source: Src,
    pub(super) tags: &'static [T],
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Val {
    True,
    Number(f64),
    /// The value, scaled.
    Input(Scale),
    Compare(Compare, f64),
    SkillData(&'static str, Datum),
    /// `{ mod = createMod(name, "FLAG", true, "Config") }`.
    MinionFlag(&'static str),
    Nested(&'static Spec),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Compare {
    Equal,
    AtLeast,
    AtMost,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Datum {
    Bool(bool),
    Input(Scale),
}

impl Val {
    fn reads_number(self) -> bool {
        match self {
            Self::Input(_) | Self::Compare(..) | Self::SkillData(_, Datum::Input(_)) => true,
            Self::Nested(spec) => spec.value.reads_number(),
            Self::True
            | Self::Number(_)
            | Self::SkillData(_, Datum::Bool(_))
            | Self::MinionFlag(_) => false,
        }
    }
}

/// `(clamp(value) + offset) * factor`, where clamping applies the cap, then the floor.
#[derive(Clone, Copy, Debug)]
pub(super) struct Scale {
    pub(super) cap: Option<f64>,
    pub(super) floor: Option<f64>,
    pub(super) offset: f64,
    pub(super) factor: f64,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Src {
    None,
    Fixed(&'static str),
    /// The clamped value, then this text.
    Stacks(&'static str),
}

/// A tag, built as PoB writes it.
#[derive(Clone, Copy, Debug)]
pub(super) enum T {
    Cond(&'static str),
    NotCond(&'static str),
    Conds(&'static [&'static str]),
    Multiplier(&'static str),
    ActorCond(ActorLink, &'static str, bool),
    GlobalEffect(Option<&'static str>, Option<&'static str>),
    SkillName(&'static str, NameMatch, bool),
    SkillId(&'static str),
    SkillType(&'static str),
    StatThreshold(&'static str, f64),
    IgnoreCond,
}

/// An input a calc module reads straight from `configInput`, besides any `apply`.
#[derive(Clone, Copy, Debug)]
pub(in crate::stages) struct DirectRead {
    pub(super) var: &'static str,
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the PoB site the entry was reviewed against")
    )]
    pub(super) site: &'static str,
    pub(super) reacts: Reacts,
}

/// When a direct read changes a result the engine does not model.
#[derive(Clone, Copy, Debug)]
pub(in crate::stages) enum Reacts {
    /// Never: an engine stage reads it.
    Engine,
    /// When [`reads_number`](Reacts::reads_number) does not hold: the input is `true` or text.
    Number,
    /// Never: PoB only shows it in a breakdown.
    Breakdown,
    /// When it is set, where the default is not, or the other way round.
    Set,
    /// When it differs from its default.
    Differs,
    /// When it is a number above `data.misc.<name>`.
    Above(&'static str),
}

impl Reacts {
    /// Whether a `Number` direct read takes `value`: a number, or `false`, which leaves the
    /// placeholder.
    pub(in crate::stages) fn reads_number(value: &ConfigInput) -> bool {
        matches!(value, ConfigInput::Number(_) | ConfigInput::Boolean(false))
    }
}

impl DirectRead {
    /// The direct read of `var`, if a calc module makes one.
    pub(in crate::stages) fn of(var: &str) -> Option<&'static Self> {
        DIRECT_READS.iter().find(|read| read.var == var)
    }

    pub(in crate::stages) fn reacts(&self) -> Reacts {
        self.reacts
    }
}

impl Rule {
    /// Whether the rule covers `value`.
    pub(in crate::stages) fn covers(&self, value: &ConfigInput) -> bool {
        match (self.values, self.legacy(value)) {
            (Values::Only(choices), _) => choices.iter().any(|choice| choice.is(value)),
            (Values::Any | Values::OrBoolean, value) => {
                matches!(value, ConfigInput::Number(_)) || !self.reads_number()
            }
        }
    }

    fn legacy(&self, value: &ConfigInput) -> ConfigInput {
        match (self.values, value) {
            (Values::OrBoolean, ConfigInput::Boolean(flag)) => {
                ConfigInput::Number(if *flag { 1.0 } else { 0.0 })
            }
            _ => value.clone(),
        }
    }

    fn reads_number(&self) -> bool {
        let reads =
            |spec: &Spec| spec.value.reads_number() || matches!(spec.source, Src::Stacks(_));
        self.always.specs().any(|spec| reads(&spec))
            || self
                .groups
                .iter()
                .any(|group| group.when.reads_number() || group.mods.iter().any(reads))
    }

    /// The mods the rule adds to `side` for `value`, which it [covers](Self::covers).
    ///
    /// # Errors
    ///
    /// [`CalcError::MissingData`] when the data lacks a skill type a tag names.
    pub(in crate::stages) fn mods(
        &self,
        side: ActorRef,
        value: &ConfigInput,
        tables: Tables<'_>,
    ) -> Result<Vec<Modifier>, CalcError> {
        let value = &self.legacy(value);
        let number = match value {
            ConfigInput::Number(number) => *number,
            ConfigInput::Text(_) | ConfigInput::Boolean(_) => 0.0,
        };
        let held = self.groups.iter().filter(|group| group.when.holds(value));
        self.always
            .specs()
            .chain(held.flat_map(|group| group.mods.iter().copied()))
            .filter(|spec| spec.side == side)
            .map(|spec| spec.build(number, tables))
            .collect()
    }
}

impl When {
    fn holds(self, value: &ConfigInput) -> bool {
        match self {
            Self::Is(choice) => choice.is(value),
            Self::In(choices) => choices.iter().any(|choice| choice.is(value)),
            Self::Below(limit) => matches!(value, ConfigInput::Number(number) if *number < limit),
            Self::Above(limit) => matches!(value, ConfigInput::Number(number) if *number > limit),
        }
    }

    fn reads_number(self) -> bool {
        match self {
            Self::Below(_) | Self::Above(_) => true,
            Self::Is(_) | Self::In(_) => false,
        }
    }
}

impl Compare {
    fn holds(self, value: f64, than: f64) -> bool {
        match self {
            Self::Equal => (value - than).abs().total_cmp(&0.0).is_eq(),
            Self::AtLeast => value >= than,
            Self::AtMost => value <= than,
        }
    }
}

impl Choice {
    /// Lua's `value == choice`.
    fn is(self, value: &ConfigInput) -> bool {
        match (self, value) {
            (Self::Text(choice), ConfigInput::Text(value)) => choice == &**value,
            (Self::Number(choice), ConfigInput::Number(value)) => {
                (choice - value).abs().total_cmp(&0.0).is_eq()
            }
            _ => false,
        }
    }
}

impl Scale {
    fn clamp(self, value: f64) -> f64 {
        let capped = self.cap.map_or(value, |cap| lua::min(value, cap));
        self.floor.map_or(capped, |floor| lua::max(capped, floor))
    }

    fn apply(self, value: f64) -> f64 {
        (self.clamp(value) + self.offset) * self.factor
    }
}

impl Spec {
    fn build(&self, number: f64, tables: Tables<'_>) -> Result<Modifier, CalcError> {
        let value = match self.value {
            Val::True => ModValue::Bool(true),
            Val::Number(value) => ModValue::Number(value),
            Val::Input(scale) => ModValue::Number(scale.apply(number)),
            Val::Compare(compare, than) => ModValue::Bool(compare.holds(number, than)),
            Val::SkillData(key, datum) => {
                let value = match datum {
                    Datum::Bool(flag) => ModValue::Bool(flag),
                    Datum::Input(scale) => ModValue::Number(scale.apply(number)),
                };
                let mut table = LuaTable::new();
                for (key, value) in [("key", text(key)), ("value", value)] {
                    let inserted = table.insert(TableKey::Str(key.into()), value);
                    debug_assert!(inserted.is_ok(), "only a nested mod is keyed `mod`");
                }
                ModValue::Table(table)
            }
            Val::Nested(spec) => {
                let mut table = LuaTable::new();
                table.set_nested_mod(Some(spec.build(number, tables)?));
                ModValue::Table(table)
            }
            Val::MinionFlag(name) => {
                let mut table = LuaTable::new();
                let nested = NewMod::new(name, ModKind::Flag, true).source("Config");
                table.set_nested_mod(Some(nested.build()));
                ModValue::Table(table)
            }
        };
        let tags = self
            .tags
            .iter()
            .map(|tag| tag.build(tables))
            .collect::<Result<Vec<_>, _>>()?;
        let modifier = NewMod::new(self.name, self.kind, value).tags(tags);
        Ok(match self.source {
            Src::None => modifier,
            Src::Fixed(source) => modifier.source(source),
            Src::Stacks(suffix) => {
                let clamped = match self.value {
                    Val::Input(scale) => scale.clamp(number),
                    Val::True
                    | Val::Number(_)
                    | Val::Compare(..)
                    | Val::SkillData(..)
                    | Val::MinionFlag(_)
                    | Val::Nested(_) => number,
                };
                modifier.source(&format!("{}{suffix}", tostring(clamped)))
            }
        }
        .build())
    }
}

impl T {
    fn build(self, tables: Tables<'_>) -> Result<TagKind, CalcError> {
        Ok(match self {
            Self::Cond(var) => condition(var),
            Self::NotCond(var) => not_condition(var),
            Self::Conds(vars) => TagKind::Condition(ConditionTag {
                actor: None,
                vars: OneOrList::List(vars.iter().map(|&var| VarId::from_pob(var)).collect()),
                neg: false,
            }),
            Self::Multiplier(var) => multiplier(var).into(),
            Self::ActorCond(actor, var, neg) => {
                let mut tag = actor_condition(actor, &[var]);
                if let TagKind::ActorCondition(fields) = &mut tag {
                    fields.neg = neg;
                }
                tag
            }
            Self::GlobalEffect(effect_type, effect_name) => {
                let mut fields = vec![("type", text("GlobalEffect"))];
                fields.extend(effect_type.map(|value| ("effectType", text(value))));
                fields.extend(effect_name.map(|value| ("effectName", text(value))));
                raw(&fields)
            }
            Self::SkillName(name, matching, summon) => TagKind::SkillName(SkillNameTag {
                names: OneOrList::One(name.into()),
                matching,
                summon,
                neg: false,
            }),
            Self::SkillId(id) => TagKind::SkillId(SkillIdTag {
                skill_id: Some(id.into()),
            }),
            Self::SkillType(name) => {
                let missing = CalcError::MissingData {
                    table: "SkillType",
                    key: name,
                };
                let id = tables.constant("SkillType", name)?;
                skill_type(SkillTypeId::from_pob(id).ok_or(missing)?)
            }
            Self::StatThreshold(stat, threshold) => {
                TagKind::StatThreshold(Box::new(StatThresholdTag {
                    stats: OneOrList::One(OutputName::from_pob(stat)),
                    threshold: StatAmount::Value(Number::Value(threshold)),
                    threshold_percent: None,
                    upper: false,
                }))
            }
            Self::IgnoreCond => raw(&[("type", text("IgnoreCond"))]),
        })
    }
}

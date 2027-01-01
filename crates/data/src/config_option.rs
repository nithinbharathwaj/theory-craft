//! The config tab's option list: the declarative data of PoB's `Modules/ConfigOptions.lua`.
//!
//! Each entry is a section header, a label that heads a group of options, or an option. An option's metadata (its control, label,
//! defaults and the rules for when it is shown) is data; what it does to a build is its `apply`
//! function, which the data names by its [`FnRef`] for the engine to implement.

// Behaviour reference: src/Modules/ConfigOptions.lua, src/Classes/ConfigTab.lua
// ConfigTabClass:ConfigTab (controls, shown and default state) and BuildModList @ 868135ae

use tc_core::canon::CanonValue;
use tc_core::model::FnRef;

use crate::config::ConfigInput;
use crate::error::RecordProblem;
use crate::node::NodeId;
use crate::read::{At, Problem};

/// One entry of the config tab's option list, in PoB's order.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfigEntry {
    /// A section header; the options after it, up to the next header, are in the section.
    Section(ConfigSection),
    /// A label that heads the options after it.
    Label(ConfigLabel),
    /// An option.
    Option(Box<ConfigOption>),
}

/// A label among the options, shown under the same rules as an option.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConfigLabel {
    /// The text, with PoB's colour escapes.
    pub text: Box<str>,
    /// The rules for showing the label; it is shown when every rule holds.
    pub shown_if: Box<[ShowRule]>,
}

/// A section of the config tab.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ConfigSection {
    /// The section's title, such as `General`.
    pub title: Box<str>,
    /// The column PoB places the section in, from 1.
    pub column: u32,
}

/// A config option.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ConfigOption {
    /// The input the option sets, PoB's `var`. Two options may share one.
    pub var: Box<str>,
    /// The control the option shows, with what it holds.
    pub control: Control,
    /// The label, with PoB's colour escapes.
    pub label: Option<Box<str>>,
    /// The help text.
    pub tooltip: Option<Tooltip>,
    /// A function that draws the whole tooltip, in place of [`Self::tooltip`].
    pub tooltip_function: Option<FnRef>,
    /// The input a new config set holds, PoB's `defaultState`.
    pub default_state: Option<ConfigInput>,
    /// The placeholder a new config set holds, PoB's `defaultPlaceholderState`.
    pub default_placeholder: Option<ConfigInput>,
    /// What the option does to a build, given its value.
    pub apply: Option<FnRef>,
    /// The rules for showing the option; it is shown when every rule holds.
    pub shown_if: Box<[ShowRule]>,
    /// The conditions whose use, while the option is set, makes each of its rules whose kind
    /// [accepts them](ShowRule::accepts_implied) hold; every rule must still hold.
    pub implies: Box<[Implied]>,
    /// Whether the option exists only for old builds: "show all" does not show it.
    pub legacy: bool,
    /// Whether the option stays hidden when its rules fail, even when it is set.
    pub hide_if_invalid: bool,
    /// Whether a value other than the default is not highlighted.
    pub do_not_highlight: bool,
    /// The text an empty control shows.
    pub inactive_text: Option<Box<str>>,
}

/// The control of an option, PoB's `type`.
#[derive(Clone, Debug, PartialEq)]
pub enum Control {
    /// A checkbox.
    Check,
    /// A count: digits only; zero does not apply the option.
    Count,
    /// A count that applies at zero, and may be negative.
    CountAllowZero,
    /// An integer, which may be negative.
    Integer,
    /// A non-negative decimal number.
    Float,
    /// A drop-down list.
    List {
        /// The choices, in order.
        items: Box<[ListItem]>,
        /// The one-based index of the choice a new config set holds.
        default_index: Option<u32>,
    },
    /// A text field.
    Text {
        /// Whether the field can be resized.
        resizable: bool,
    },
}

/// A choice of a list option.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ListItem {
    /// The input the choice sets.
    pub value: ConfigInput,
    /// The label, with PoB's colour escapes.
    pub label: Box<str>,
}

/// The help text of an option.
#[derive(Clone, Debug, PartialEq)]
pub enum Tooltip {
    /// Fixed text, with PoB's colour escapes.
    Text(Box<str>),
    /// Text a function computes from the build.
    Function(FnRef),
}

/// A rule for showing an option: it holds when any of its names is in use, or, for a rule that
/// [accepts them](Self::accepts_implied), when the option is set and one of its
/// [`ConfigOption::implies`] conditions is in use.
#[derive(Clone, Debug, PartialEq)]
pub enum ShowRule {
    /// A node is allocated, or a keystone among them is added (`ifNode`).
    Node(Box<[NodeId]>),
    /// An active skill has a skill type, by its `SkillType` value (`ifSkillType`).
    SkillType(Box<[u32]>),
    /// A skill is in use (`ifSkill`).
    Skill {
        /// The skills' names.
        names: Box<[Box<str>]>,
        /// Whether a transfigured gem of a named skill also counts (`includeTransfigured`).
        include_transfigured: bool,
    },
    /// A name of the kind is in use.
    Named {
        /// What the names are.
        kind: NameKind,
        /// The names; the rule holds when any is in use.
        names: Box<[Box<str>]>,
    },
}

/// What the names of a [`ShowRule::Named`] are, and where PoB looks them up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum NameKind {
    /// Other options' inputs, which must be set (`ifOption`).
    Option,
    /// Player conditions a mod reads (`ifCond`).
    Condition,
    /// Minion conditions a mod reads (`ifMinionCond`).
    MinionCondition,
    /// Enemy conditions a mod reads (`ifEnemyCond`).
    EnemyCondition,
    /// Player multipliers a mod reads (`ifMult`).
    Multiplier,
    /// Enemy multipliers a mod reads (`ifEnemyMult`).
    EnemyMultiplier,
    /// Stats a per-stat mod reads (`ifStat`).
    Stat,
    /// Enemy stats a per-stat mod reads (`ifEnemyStat`).
    EnemyStat,
    /// Tag types a mod has (`ifTagType`).
    TagType,
    /// Flags of the main skill, or the minion's main skill (`ifFlag`).
    Flag,
    /// Flags of the player's main skill, with no minion (`ifPlayerFlag`).
    PlayerFlag,
    /// Flags of the minion's mods (`ifMinionFlag`).
    MinionFlag,
    /// Mod names a mod reads (`ifMod`).
    Mod,
    /// Skill flags of an active skill (`ifSkillFlag`).
    SkillFlag,
    /// Skill data keys of an active skill (`ifSkillData`).
    SkillData,
    /// Gem families of a support of an active skill (`ifGemFamily`).
    GemFamily,
}

impl ShowRule {
    /// Whether the rule also holds when its option is set and an implied condition is in use.
    #[must_use]
    pub fn accepts_implied(&self) -> bool {
        match self {
            Self::Named { kind, .. } => kind.accepts_implied(),
            Self::Node(_) | Self::SkillType(_) | Self::Skill { .. } => false,
        }
    }
}

impl NameKind {
    /// Whether a rule of this kind also holds when its option is set and an implied condition
    /// is in use: the rules on what mods read, not those on options, flags, skills or gems.
    #[must_use]
    pub fn accepts_implied(self) -> bool {
        match self {
            Self::Condition
            | Self::MinionCondition
            | Self::EnemyCondition
            | Self::Multiplier
            | Self::EnemyMultiplier
            | Self::Stat
            | Self::EnemyStat
            | Self::TagType
            | Self::Mod => true,
            Self::Option
            | Self::Flag
            | Self::PlayerFlag
            | Self::MinionFlag
            | Self::SkillFlag
            | Self::SkillData
            | Self::GemFamily => false,
        }
    }

    /// Every kind with its PoB field, in the order ConfigTab adds the rules.
    const FIELDS: [(Self, &'static str); 16] = [
        (Self::Option, "ifOption"),
        (Self::Condition, "ifCond"),
        (Self::MinionCondition, "ifMinionCond"),
        (Self::EnemyCondition, "ifEnemyCond"),
        (Self::Multiplier, "ifMult"),
        (Self::EnemyMultiplier, "ifEnemyMult"),
        (Self::Stat, "ifStat"),
        (Self::EnemyStat, "ifEnemyStat"),
        (Self::TagType, "ifTagType"),
        (Self::Flag, "ifFlag"),
        (Self::PlayerFlag, "ifPlayerFlag"),
        (Self::MinionFlag, "ifMinionFlag"),
        (Self::Mod, "ifMod"),
        (Self::SkillFlag, "ifSkillFlag"),
        (Self::SkillData, "ifSkillData"),
        (Self::GemFamily, "ifGemFamily"),
    ];
}

/// A condition whose use lets a set option's rules that accept it hold (see
/// [`ShowRule::accepts_implied`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Implied {
    /// A player condition (`implyCond`, `implyCondList`).
    Condition(Box<str>),
    /// A minion condition (`implyMinionCond`).
    MinionCondition(Box<str>),
    /// An enemy condition (`implyEnemyCond`).
    EnemyCondition(Box<str>),
}

/// The fields of a section header.
const SECTION_FIELDS: [&str; 2] = ["section", "col"];

/// The fields of an option other than its show rules.
const OPTION_FIELDS: [&str; 17] = [
    "var",
    "type",
    "label",
    "tooltip",
    "tooltipFunc",
    "defaultState",
    "defaultPlaceholderState",
    "defaultIndex",
    "list",
    "resizable",
    "apply",
    "implyCond",
    "implyCondList",
    "implyMinionCond",
    "implyEnemyCond",
    "legacy",
    "hideIfInvalid",
];

/// The option fields that only set a display behaviour.
const DISPLAY_FIELDS: [&str; 2] = ["doNotHighlight", "inactiveText"];

/// The show rule fields that are not a [`NameKind`]'s.
const RULE_FIELDS: [&str; 4] = ["ifNode", "ifSkillType", "ifSkill", "includeTransfigured"];

impl ConfigEntry {
    /// Reads one record of the config options file.
    pub(crate) fn read(at: &At<'_>) -> Result<Self, Problem> {
        if at.opt_field("section")?.is_some() {
            at.only_fields(&[&SECTION_FIELDS])?;
            return Ok(Self::Section(ConfigSection {
                title: at.field("section")?.text()?,
                column: at.field("col")?.u32()?,
            }));
        }
        let names = NameKind::FIELDS.map(|(_, field)| field);
        if at.opt_field("var")?.is_none() && at.opt_field("type")?.is_none() {
            at.only_fields(&[&["label"], &RULE_FIELDS, &names])?;
            return Ok(Self::Label(ConfigLabel {
                text: at.field("label")?.text()?,
                shown_if: ShowRule::read_all(at)?,
            }));
        }
        at.only_fields(&[&OPTION_FIELDS, &DISPLAY_FIELDS, &RULE_FIELDS, &names])?;
        Ok(Self::Option(Box::new(ConfigOption {
            var: at.field("var")?.text()?,
            control: Control::read(at)?,
            label: optional(at, "label", At::text)?,
            tooltip: optional(at, "tooltip", Tooltip::read)?,
            tooltip_function: optional(at, "tooltipFunc", At::function)?,
            default_state: optional(at, "defaultState", ConfigInput::read)?,
            default_placeholder: optional(at, "defaultPlaceholderState", ConfigInput::read)?,
            apply: optional(at, "apply", At::function)?,
            shown_if: ShowRule::read_all(at)?,
            implies: Implied::read_all(at)?,
            legacy: flag(at, "legacy")?,
            hide_if_invalid: flag(at, "hideIfInvalid")?,
            do_not_highlight: flag(at, "doNotHighlight")?,
            inactive_text: optional(at, "inactiveText", At::text)?,
        })))
    }
}

impl Control {
    fn read(at: &At<'_>) -> Result<Self, Problem> {
        let kind = at.field("type")?;
        let control = match kind.str()? {
            "check" => Self::Check,
            "count" => Self::Count,
            "countAllowZero" => Self::CountAllowZero,
            "integer" => Self::Integer,
            "float" => Self::Float,
            "list" => {
                let items = at.field("list")?.list(ListItem::read)?;
                let default_index = optional(at, "defaultIndex", At::u32)?;
                if default_index.is_some_and(|index| !(1..=items.len()).contains(&(index as usize)))
                {
                    return at.field("defaultIndex")?.fail(RecordProblem::WrongType);
                }
                Self::List {
                    items,
                    default_index,
                }
            }
            "text" => Self::Text {
                resizable: flag(at, "resizable")?,
            },
            _ => return kind.fail(RecordProblem::WrongType),
        };
        for (field, allowed) in [
            ("list", matches!(control, Self::List { .. })),
            ("defaultIndex", matches!(control, Self::List { .. })),
            ("resizable", matches!(control, Self::Text { .. })),
        ] {
            if let Some(field) = at.opt_field(field)?.filter(|_| !allowed) {
                return field.fail(RecordProblem::UnexpectedField);
            }
        }
        Ok(control)
    }
}

impl ListItem {
    fn read(at: &At<'_>) -> Result<Self, Problem> {
        at.only_fields(&[&["val", "label"]])?;
        Ok(Self {
            value: ConfigInput::read(&at.field("val")?)?,
            label: at.field("label")?.text()?,
        })
    }
}

impl Tooltip {
    fn read(at: &At<'_>) -> Result<Self, Problem> {
        match at.value() {
            CanonValue::Function { .. } => at.function().map(Self::Function),
            _ => at.text().map(Self::Text),
        }
    }
}

impl ShowRule {
    /// The show rules of an option, in the order ConfigTab adds them.
    fn read_all(at: &At<'_>) -> Result<Box<[Self]>, Problem> {
        let mut rules = Vec::new();
        if let Some(nodes) = at.opt_field("ifNode")? {
            rules.push(Self::Node(one_or_many(&nodes, |id| {
                id.u32().map(NodeId::new)
            })?));
        }
        for (kind, field) in NameKind::FIELDS {
            if let Some(names) = at.opt_field(field)? {
                let names = one_or_many(&names, At::text)?;
                rules.push(Self::Named { kind, names });
            }
        }
        // Without an `ifSkill` rule, `includeTransfigured` has no effect; PoB sets it on some
        // entries that have none.
        let include_transfigured = flag(at, "includeTransfigured")?;
        if let Some(skills) = at.opt_field("ifSkill")? {
            rules.push(Self::Skill {
                names: one_or_many(&skills, At::text)?,
                include_transfigured,
            });
        }
        if let Some(types) = at.opt_field("ifSkillType")? {
            rules.push(Self::SkillType(one_or_many(&types, At::u32)?));
        }
        Ok(rules.into_boxed_slice())
    }
}

impl Implied {
    fn read_all(at: &At<'_>) -> Result<Box<[Self]>, Problem> {
        let mut implied = Vec::new();
        if let Some(list) = at.opt_field("implyCondList")? {
            implied.extend(list.list(At::text)?.into_iter().map(Self::Condition));
        }
        let single: [(_, fn(_) -> _); 3] = [
            ("implyCond", Self::Condition),
            ("implyMinionCond", Self::MinionCondition),
            ("implyEnemyCond", Self::EnemyCondition),
        ];
        for (field, variant) in single {
            if let Some(name) = optional(at, field, At::text)? {
                implied.push(variant(name));
            }
        }
        Ok(implied.into_boxed_slice())
    }
}

/// A value that is one item or a sequence of items, each read by `read`.
fn one_or_many<'a, T>(
    at: &At<'a>,
    read: impl Fn(&At<'a>) -> Result<T, Problem>,
) -> Result<Box<[T]>, Problem> {
    match at.value() {
        CanonValue::Array(_) => at.list(read),
        _ => Ok(Box::new([read(at)?])),
    }
}

/// The field `name`, read by `read`, if present.
fn optional<'a, T>(
    at: &At<'a>,
    name: &str,
    read: impl Fn(&At<'a>) -> Result<T, Problem>,
) -> Result<Option<T>, Problem> {
    at.opt_field(name)?.map(|field| read(&field)).transpose()
}

/// A boolean field that is false when absent.
fn flag(at: &At<'_>, name: &str) -> Result<bool, Problem> {
    optional(at, name, At::bool).map(|value| value.unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use tc_core::canon;

    use super::*;

    fn read(text: &str) -> Result<ConfigEntry, Problem> {
        ConfigEntry::read(&At::root(&canon::decode(text.as_bytes()).unwrap()))
    }

    fn option(text: &str) -> ConfigOption {
        match read(text).unwrap() {
            ConfigEntry::Option(option) => *option,
            entry => panic!("{entry:?}"),
        }
    }

    fn function(key: &str) -> FnRef {
        FnRef {
            site: "Modules/ConfigOptions.lua:1".into(),
            key: key.into(),
        }
    }

    #[test]
    fn read_gives_a_section() {
        let entry = read(r#"{"col":2,"section":"General"}"#).unwrap();
        let want = ConfigSection {
            title: "General".into(),
            column: 2,
        };
        assert_eq!(entry, ConfigEntry::Section(want));
        assert!(read(r#"{"col":2,"label":"x","section":"General"}"#).is_err());
    }

    #[test]
    fn read_gives_a_check_option_with_its_rules_and_functions() {
        let text = r#"{"apply":{"$fn":"Modules/ConfigOptions.lua:1","key":"configOption:conditionFullLife/apply"},"defaultState":true,"ifCond":"FullLife","ifFlag":["a","b"],"ifSkillType":[5],"implyCond":"c","implyCondList":["d"],"label":"Full Life?","legacy":true,"tooltip":{"$fn":"Modules/ConfigOptions.lua:1","key":"configOption:conditionFullLife/tooltip"},"type":"check","var":"conditionFullLife"}"#;
        let option = option(text);
        assert_eq!(&*option.var, "conditionFullLife");
        assert_eq!(option.control, Control::Check);
        assert_eq!(option.label.as_deref(), Some("Full Life?"));
        let tooltip = Tooltip::Function(function("configOption:conditionFullLife/tooltip"));
        assert_eq!(option.tooltip, Some(tooltip));
        assert_eq!(
            option.apply,
            Some(function("configOption:conditionFullLife/apply"))
        );
        assert_eq!(option.default_state, Some(ConfigInput::Boolean(true)));
        let rules = [
            ShowRule::Named {
                kind: NameKind::Condition,
                names: Box::new(["FullLife".into()]),
            },
            ShowRule::Named {
                kind: NameKind::Flag,
                names: Box::new(["a".into(), "b".into()]),
            },
            ShowRule::SkillType(Box::new([5])),
        ];
        assert_eq!(&*option.shown_if, &rules);
        let implied = [
            Implied::Condition("d".into()),
            Implied::Condition("c".into()),
        ];
        assert_eq!(&*option.implies, &implied);
        assert!(option.legacy && !option.hide_if_invalid);
    }

    #[test]
    fn only_rules_on_what_mods_read_accept_implied_conditions() {
        let accepting: Vec<&str> = NameKind::FIELDS
            .iter()
            .filter(|(kind, _)| kind.accepts_implied())
            .map(|(_, field)| *field)
            .collect();
        let want = [
            "ifCond",
            "ifMinionCond",
            "ifEnemyCond",
            "ifMult",
            "ifEnemyMult",
            "ifStat",
            "ifEnemyStat",
            "ifTagType",
            "ifMod",
        ];
        assert_eq!(accepting, want);
        let others = [
            ShowRule::Node(Box::new([NodeId::new(1)])),
            ShowRule::SkillType(Box::new([1])),
            ShowRule::Skill {
                names: Box::new(["Arc".into()]),
                include_transfigured: false,
            },
        ];
        assert!(others.iter().all(|rule| !rule.accepts_implied()));
        let condition = ShowRule::Named {
            kind: NameKind::Condition,
            names: Box::new(["a".into()]),
        };
        assert!(condition.accepts_implied());
    }

    #[test]
    fn read_gives_a_label_with_its_rules() {
        let text = r#"{"ifSkill":["Arc","Spark"],"includeTransfigured":true,"label":"Arc:"}"#;
        let want = ConfigLabel {
            text: "Arc:".into(),
            shown_if: Box::new([ShowRule::Skill {
                names: Box::new(["Arc".into(), "Spark".into()]),
                include_transfigured: true,
            }]),
        };
        assert_eq!(read(text).unwrap(), ConfigEntry::Label(want));
        assert!(read(r#"{"apply":1,"label":"Arc:"}"#).is_err());
        let inert = read(r#"{"ifSkillFlag":"a","includeTransfigured":true,"label":"Arc:"}"#);
        let ConfigEntry::Label(label) = inert.unwrap() else {
            panic!("not a label");
        };
        assert!(matches!(&*label.shown_if, [ShowRule::Named { .. }]));
        assert!(read(r#"{"includeTransfigured":1,"label":"Arc:"}"#).is_err());
    }

    #[test]
    fn read_gives_a_list_option() {
        let text = r#"{"defaultIndex":2,"label":"Penalty:","list":[{"label":"Act 1","val":0},{"label":"Endgame","val":-60}],"type":"list","var":"resistancePenalty"}"#;
        let option = option(text);
        let Control::List {
            items,
            default_index,
        } = option.control
        else {
            panic!("{:?}", option.control);
        };
        assert_eq!(default_index, Some(2));
        let labels: Vec<_> = items.iter().map(|item| &*item.label).collect();
        assert_eq!(labels, ["Act 1", "Endgame"]);
        assert_eq!(items[1].value, ConfigInput::Number(-60.0));
        assert!(option.shown_if.is_empty() && option.tooltip.is_none());
    }

    #[test]
    fn read_rejects_what_the_option_list_does_not_hold() {
        let base = r#"{"type":"count","var":"x"}"#;
        assert_eq!(option(base).control, Control::Count);
        let cases = [
            r#"{"type":"count"}"#,
            r#"{"type":"slider","var":"x"}"#,
            r#"{"other":1,"type":"count","var":"x"}"#,
            r#"{"list":{"$t":"empty"},"type":"count","var":"x"}"#,
            r#"{"defaultIndex":2,"list":[{"label":"a","val":1}],"type":"list","var":"x"}"#,
            r#"{"defaultIndex":0,"list":[{"label":"a","val":1}],"type":"list","var":"x"}"#,
            r#"{"list":[{"label":"a","val":{"b":1}}],"type":"list","var":"x"}"#,
            r#"{"ifSkillType":"Attack","type":"count","var":"x"}"#,
        ];
        for case in cases {
            assert!(read(case).is_err(), "{case}");
        }
    }
}

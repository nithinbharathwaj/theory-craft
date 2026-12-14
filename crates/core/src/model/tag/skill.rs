//! Typed payloads of the tag kinds that match the skill a query is for: `SkillType`,
//! `SkillName`, `SkillId` and `BaseFlag` (design note 0001 §2).

// Behaviour reference: ModStore.lua ModStoreClass:EvalMod (SkillName :892, SkillId :927,
// SkillType :952, BaseFlag :989) @ 868135ae

use crate::model::flags::whole_number;
use crate::model::tag::fields::{Misfit, Reader, Writer, required, text};
use crate::model::tag::payload::OneOrList;
use crate::model::{LuaTable, ModValue};

/// A value of PoB's `SkillType` table, such as `SkillType.Attack` (1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkillTypeId(u32);

impl SkillTypeId {
    /// The skill type PoB numbers `value`; `None` unless `value` is a whole number in `u32`.
    #[must_use]
    pub fn from_pob(value: f64) -> Option<Self> {
        whole(value).map(Self)
    }

    /// PoB's number for the skill type.
    #[must_use]
    pub fn pob_value(self) -> f64 {
        f64::from(self.0)
    }
}

/// `SkillType`: the mod applies to a skill of a type (any of a list), or, with `neg`, to a skill
/// of none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillTypeTag {
    /// `skillType` or `skillTypeList`. `None` when PoB's parser named a type its `SkillType`
    /// table lacks, which leaves the field nil: no skill has that type.
    pub types: Option<OneOrList<SkillTypeId>>,
    /// `neg`: inverts the match.
    pub neg: bool,
}

/// `SkillName`: the mod applies to a skill with a name (any of a list), or, with `neg`, to a
/// skill with none of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillNameTag {
    /// `skillName` or `skillNameList`.
    pub names: OneOrList<Box<str>>,
    /// How a name matches the skill's name.
    pub matching: NameMatch,
    /// `summonSkill`: matches the name of the skill that summoned the minion instead.
    pub summon: bool,
    /// `neg`: inverts the match.
    pub neg: bool,
}

/// How a `SkillName` tag's names match the skill's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameMatch {
    /// Equal, ignoring case.
    Exact,
    /// `partialMatch`: the skill's name contains the name, ignoring case.
    Partial,
    /// `includeTransfigured`: the names' gem game ids are equal, so a transfigured gem matches
    /// its base gem.
    Transfigured,
}

/// `SkillId`: the mod applies to the skill whose granted effect has an id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillIdTag {
    /// `skillId`. `None` when PoB's parser looked up a skill its data lacks, which leaves the
    /// field nil: the mod applies to no skill.
    pub skill_id: Option<Box<str>>,
}

/// `BaseFlag`: the mod applies to a skill with a base flag, or, with `neg`, to a skill without it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseFlagTag {
    /// `baseFlag`, such as `duration`.
    pub flag: Box<str>,
    /// `neg`: inverts the match.
    pub neg: bool,
}

/// The type of a tag kind and its single and list fields.
struct Keys {
    kind: &'static str,
    one: &'static str,
    list: &'static str,
}

const SKILL_TYPE: Keys = Keys {
    kind: "SkillType",
    one: "skillType",
    list: "skillTypeList",
};
const SKILL_NAME: Keys = Keys {
    kind: "SkillName",
    one: "skillName",
    list: "skillNameList",
};

/// A whole number that fits a `u32`.
fn whole(x: f64) -> Option<u32> {
    u32::try_from(whole_number(x)?).ok()
}

/// A Lua number that is a whole number in `u32`.
fn index(value: &ModValue) -> Option<u32> {
    match value {
        ModValue::Number(x) => whole(*x),
        _ => None,
    }
}

/// A Lua string, kept as its text.
fn name(value: &ModValue) -> Option<Box<str>> {
    text(value).map(Box::from)
}

/// The Lua value of a name.
fn name_value(name: &str) -> ModValue {
    ModValue::Str(name.into())
}

impl SkillTypeTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        let item = |value: &ModValue| index(value).map(SkillTypeId);
        Ok(Self {
            types: fields.one_or_list_of(SKILL_TYPE.one, SKILL_TYPE.list, item)?,
            neg: fields.switch("neg")?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new(SKILL_TYPE.kind);
        let item = |id: &SkillTypeId| ModValue::Number(id.pob_value());
        fields.one_or_list_of(SKILL_TYPE.one, SKILL_TYPE.list, self.types.as_ref(), item);
        fields.switch("neg", self.neg);
        fields.finish()
    }
}

impl SkillNameTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        let names = fields.one_or_list_of(SKILL_NAME.one, SKILL_NAME.list, name)?;
        let partial = fields.switch("partialMatch")?;
        let transfigured = fields.switch("includeTransfigured")?;
        let matching = match (partial, transfigured) {
            (false, false) => NameMatch::Exact,
            (true, false) => NameMatch::Partial,
            (false, true) => NameMatch::Transfigured,
            (true, true) => return Err("partialMatch".into()),
        };
        Ok(Self {
            names: required(names, SKILL_NAME.one)?,
            matching,
            summon: fields.switch("summonSkill")?,
            neg: fields.switch("neg")?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new(SKILL_NAME.kind);
        let names = Some(&self.names);
        fields.one_or_list_of(SKILL_NAME.one, SKILL_NAME.list, names, |n| name_value(n));
        fields.switch("partialMatch", self.matching == NameMatch::Partial);
        let transfigured = self.matching == NameMatch::Transfigured;
        fields.switch("includeTransfigured", transfigured);
        fields.switch("summonSkill", self.summon);
        fields.switch("neg", self.neg);
        fields.finish()
    }
}

impl SkillIdTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            skill_id: fields.name("skillId", |s| s.into())?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new("SkillId");
        fields.name("skillId", self.skill_id.as_deref());
        fields.finish()
    }
}

impl BaseFlagTag {
    pub(super) fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            flag: required(fields.name("baseFlag", |s| s.into())?, "baseFlag")?,
            neg: fields.switch("neg")?,
        })
    }

    pub(super) fn write(&self) -> LuaTable {
        let mut fields = Writer::new("BaseFlag");
        fields.name("baseFlag", Some(&*self.flag));
        fields.switch("neg", self.neg);
        fields.finish()
    }
}

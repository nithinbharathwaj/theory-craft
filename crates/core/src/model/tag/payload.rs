//! Typed payloads of the tag kinds that M1 evaluates, and the dispatch to every typed kind
//! (design note 0001 §2).
//!
//! Each payload models PoB's meaning, not its keys: an either/or pair is one enum, a genuine
//! option is an `Option`, and a switch is a `bool` that PoB writes as `true` or leaves out.

// Behaviour reference: ModStore.lua getActor (lines 73-80), ModStoreClass:EvalMod (Multiplier
// :496, MultiplierThreshold :574, PerStat :605, PercentStat :654, StatThreshold :704,
// Condition :742, ActorCondition :773); ModParser.lua numeral tag fields from captures after the
// first, which stay strings (lines 6610, 6646; for example 5291-5292), and the `actor` that
// parseMod sets on the first tag of an `EnemyModifier`'s mod (line 7001) @ 0ed218c5;
// CalcActiveSkill.lua checkForScalarMultiplier (`scalar`, lines 52-67) @ 868135ae

use crate::model::tag::TagKind;
use crate::model::tag::effect::GlobalEffectTag;
use crate::model::tag::fields::{Misfit, Reader, Writer, required};
use crate::model::tag::gear::{ItemConditionTag, SocketedInTag};
use crate::model::tag::scale::{DistanceRampTag, LimitTag};
use crate::model::tag::skill::{
    AnyOfTag, BaseFlagTag, GEM_TAG, KeywordFlagAndTag, MONSTER_TAG, ModFlagOrTag, SKILL_PART,
    SLOT_NAME, SkillIdTag, SkillNameTag, SkillTypeTag, index, index_value, name, name_value,
};
use crate::model::{LuaTable, OutputName, VarId};

/// The actor a tag reads from, as PoB's `getActor` resolves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActorLink {
    /// `player`: the player, found through this actor, its parent or its enemy.
    Player,
    /// `parent`: the actor that owns a minion.
    Parent,
    /// `enemy`: the actor's enemy.
    Enemy,
    /// `minion`: the actor's minion.
    Minion,
    /// `partyMembers`: the party.
    PartyMembers,
}

impl ActorLink {
    /// Every link PoB's data names.
    pub const ALL: [Self; 5] = [
        Self::Player,
        Self::Parent,
        Self::Enemy,
        Self::Minion,
        Self::PartyMembers,
    ];

    /// The link for PoB's actor string; `None` for any other string.
    #[must_use]
    pub fn from_pob(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|link| link.pob_name() == name)
    }

    /// PoB's actor string.
    #[must_use]
    pub fn pob_name(self) -> &'static str {
        match self {
            Self::Player => "player",
            Self::Parent => "parent",
            Self::Enemy => "enemy",
            Self::Minion => "minion",
            Self::PartyMembers => "partyMembers",
        }
    }
}

/// One name (`var`, `stat`) or a list of names (`varList`, `statList`).
///
/// A condition matches any name in a list; a multiplier or stat sums over it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OneOrList<T> {
    /// A single name.
    One(T),
    /// A list of names, in PoB's order.
    List(Vec<T>),
}

/// The conditions or multipliers a tag reads.
pub type VarSet = OneOrList<VarId>;

/// A number, or the multiplier that supplies it (`limit` or `limitVar`, for example).
#[derive(Clone, Debug, PartialEq)]
pub enum Amount {
    /// A fixed number.
    Value(Number),
    /// The value of a multiplier.
    Var(VarId),
}

/// A numeric tag field: a Lua number, or a numeral string that PoB's parser stored as the text it
/// captured, such as `div = "1"`. Lua converts a numeral wherever PoB does arithmetic on it.
#[derive(Clone, Debug, PartialEq)]
pub enum Number {
    /// A Lua number.
    Value(f64),
    /// A numeral string.
    Numeral(Numeral),
}

impl Number {
    /// The number, with a numeral converted as Lua converts it.
    #[must_use]
    pub fn value(&self) -> f64 {
        match self {
            Self::Value(x) => *x,
            Self::Numeral(numeral) => numeral.value(),
        }
    }
}

impl From<f64> for Number {
    fn from(x: f64) -> Self {
        Self::Value(x)
    }
}

/// A decimal number kept as its text: ASCII digits, optionally followed by `.` and more digits.
///
/// Every such text converts to the same `f64` in Lua and in Rust, because both round decimal
/// input correctly.
///
/// ```
/// use tc_core::model::Numeral;
///
/// let numeral = Numeral::new("1.5").ok_or("not a numeral")?;
/// assert_eq!((numeral.as_str(), numeral.value()), ("1.5", 1.5));
/// assert_eq!(Numeral::new("1e3"), None);
/// # Ok::<(), &str>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Numeral {
    text: Box<str>,
    value: f64,
}

impl Numeral {
    /// The numeral `text`; `None` unless it is digits with an optional `.` and digits.
    #[must_use]
    pub fn new(text: &str) -> Option<Self> {
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let decimal = match text.split_once('.') {
            Some((whole, fraction)) => digits(whole) && digits(fraction),
            None => digits(text),
        };
        if !decimal {
            return None;
        }
        Some(Self {
            text: text.into(),
            value: text.parse().ok()?,
        })
    }

    /// The text, as PoB stores it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The number Lua converts the text to.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }
}

/// How a limit applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LimitMode {
    /// Caps the multiplier before it scales the value.
    Cap,
    /// Caps the scaled value from above (`limitTotal`).
    Total,
    /// Caps the scaled value from below (`limitNegTotal`).
    NegTotal,
}

/// A tag's limit: its amount and how it applies.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// `limit` or `limitVar`.
    pub amount: Amount,
    /// Whether it caps the multiplier or the total.
    pub mode: LimitMode,
}

/// `Condition`: the mod applies while a condition holds (any of a list), or, with `neg`, while
/// it does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionTag {
    /// `actor`, which PoB's parser sets on the first tag of a mod it applies to the enemy for
    /// text "against you" (`actorEnemy`), whatever the tag's type. PoB's `EvalMod` does not read
    /// it for a `Condition`: the condition is still read on the evaluating store.
    pub actor: Option<ActorLink>,
    /// `var` or `varList`.
    pub vars: VarSet,
    /// `neg`: inverts the match.
    pub neg: bool,
}

/// `ActorCondition`: a condition read on another actor. Without `vars` it matches when the
/// query's actor is `actor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorConditionTag {
    /// `actor`; `None` reads this actor.
    pub actor: Option<ActorLink>,
    /// `var` or `varList`.
    pub vars: Option<VarSet>,
    /// `neg`: inverts the match.
    pub neg: bool,
}

/// `Multiplier`: scales the value by a multiplier, rounded down after division.
#[derive(Clone, Debug, PartialEq)]
pub struct MultiplierTag {
    /// `actor` whose multipliers are read.
    pub actor: Option<ActorLink>,
    /// `limitActor` whose multiplier supplies `limitVar`.
    pub limit_actor: Option<ActorLink>,
    /// `var` or `varList`, summed.
    pub vars: VarSet,
    /// `div`. Independent of `div_var`, because PoB writes the divisor back into the tag.
    pub div: Option<Number>,
    /// `divVar`: the multiplier that supplies `div`.
    pub div_var: Option<VarId>,
    /// `limit` or `limitVar`, with its mode.
    pub limit: Option<Limit>,
    /// `invert`: uses the reciprocal of a non-zero multiplier.
    pub invert: bool,
    /// `base`: added after scaling.
    pub base: Option<Number>,
    /// `scalar`: the multiplier whose sum, as a percentage, scales the skill stat value this
    /// mod is merged with (`1 + scalar / 100`). Only the stat map merge reads it; `EvalMod`
    /// does not.
    pub scalar: Option<VarId>,
}

/// `MultiplierThreshold`: the mod applies while a multiplier is at least (or, with `upper`, at
/// most) a threshold.
#[derive(Clone, Debug, PartialEq)]
pub struct MultiplierThresholdTag {
    /// `actor` whose multipliers are read.
    pub actor: Option<ActorLink>,
    /// `thresholdActor` whose multiplier supplies `thresholdVar`.
    pub threshold_actor: Option<ActorLink>,
    /// `var` or `varList`, summed.
    pub vars: VarSet,
    /// `threshold` or `thresholdVar`.
    pub threshold: Amount,
    /// `upper`: the threshold is a maximum.
    pub upper: bool,
    /// `equals`: the multiplier must equal the threshold.
    pub equals: bool,
    /// `scalar`: the multiplier whose sum, as a percentage, scales the skill stat value this
    /// mod is merged with (`1 + scalar / 100`). Only the stat map merge reads it; `EvalMod`
    /// does not.
    pub scalar: Option<VarId>,
}

impl ConditionTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            actor: fields.actor("actor")?,
            vars: required(fields.vars()?, "var")?,
            neg: fields.switch("neg")?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("Condition");
        fields.actor("actor", self.actor);
        fields.vars(Some(&self.vars));
        fields.switch("neg", self.neg);
        fields.finish()
    }
}

impl ActorConditionTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            actor: fields.actor("actor")?,
            vars: fields.vars()?,
            neg: fields.switch("neg")?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("ActorCondition");
        fields.actor("actor", self.actor);
        fields.vars(self.vars.as_ref());
        fields.switch("neg", self.neg);
        fields.finish()
    }
}

impl MultiplierTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            actor: fields.actor("actor")?,
            limit_actor: fields.actor("limitActor")?,
            vars: required(fields.vars()?, "var")?,
            div: fields.number("div")?,
            div_var: fields.name("divVar", VarId::from_pob)?,
            limit: fields.limit()?,
            invert: fields.switch("invert")?,
            base: fields.number("base")?,
            scalar: fields.name("scalar", VarId::from_pob)?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("Multiplier");
        fields.actor("actor", self.actor);
        fields.actor("limitActor", self.limit_actor);
        fields.vars(Some(&self.vars));
        fields.number("div", self.div.as_ref());
        fields.name("divVar", self.div_var.as_ref().map(VarId::pob_name));
        fields.limit(self.limit.as_ref());
        fields.switch("invert", self.invert);
        fields.number("base", self.base.as_ref());
        fields.name("scalar", self.scalar.as_ref().map(VarId::pob_name));
        fields.finish()
    }
}

impl MultiplierThresholdTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            actor: fields.actor("actor")?,
            threshold_actor: fields.actor("thresholdActor")?,
            vars: required(fields.vars()?, "var")?,
            threshold: required(fields.amount("threshold", "thresholdVar")?, "threshold")?,
            upper: fields.switch("upper")?,
            equals: fields.switch("equals")?,
            scalar: fields.name("scalar", VarId::from_pob)?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("MultiplierThreshold");
        fields.actor("actor", self.actor);
        fields.actor("thresholdActor", self.threshold_actor);
        fields.vars(Some(&self.vars));
        fields.amount("threshold", "thresholdVar", Some(&self.threshold));
        fields.switch("upper", self.upper);
        fields.switch("equals", self.equals);
        fields.name("scalar", self.scalar.as_ref().map(VarId::pob_name));
        fields.finish()
    }
}

/// `PerStat`: scales the value by an output stat, rounded down after division.
#[derive(Clone, Debug, PartialEq)]
pub struct PerStatTag {
    /// `actor` whose stats are read; an unresolved actor reads this one.
    pub actor: Option<ActorLink>,
    /// `stat` or `statList`, summed.
    pub stats: StatSet,
    /// `div`. Independent of `div_var`, because PoB writes the divisor back into the tag.
    pub div: Option<Number>,
    /// `divVar`: the multiplier that supplies `div`.
    pub div_var: Option<VarId>,
    /// `limit` or `limitVar`; never [`LimitMode::NegTotal`].
    pub limit: Option<Limit>,
    /// `base`: added after scaling.
    pub base: Option<Number>,
}

/// `PercentStat`: scales the value by a percentage of an output stat, rounded up.
#[derive(Clone, Debug, PartialEq)]
pub struct PercentStatTag {
    /// `actor` whose stats are read; an unresolved actor reads this one.
    pub actor: Option<ActorLink>,
    /// `stat` or `statList`, summed.
    pub stats: StatSet,
    /// `percent` or `percentVar`.
    pub percent: Option<Amount>,
    /// `floor`: rounds the scaled stat down first.
    pub floor: bool,
    /// `limit` or `limitVar`; never [`LimitMode::NegTotal`].
    pub limit: Option<Limit>,
    /// `base`: added after scaling.
    pub base: Option<Number>,
}

/// `StatThreshold`: the mod applies while an output stat is at least (or, with `upper`, at
/// most) a threshold.
#[derive(Clone, Debug, PartialEq)]
pub struct StatThresholdTag {
    /// `stat` or `statList`, summed.
    pub stats: StatSet,
    /// `threshold` or `thresholdStat`.
    pub threshold: StatAmount,
    /// `thresholdPercent` or `thresholdPercentVar`: scales the threshold.
    pub threshold_percent: Option<Amount>,
    /// `upper`: the threshold is a maximum.
    pub upper: bool,
}

/// The output stats a tag reads.
pub type StatSet = OneOrList<OutputName>;

/// A number, or the output stat that supplies it (`threshold` or `thresholdStat`).
#[derive(Clone, Debug, PartialEq)]
pub enum StatAmount {
    /// A fixed number.
    Value(Number),
    /// The value of an output stat.
    Stat(OutputName),
}

/// A limit that cannot cap from below.
fn upper_limit(fields: &mut Reader) -> Result<Option<Limit>, Misfit> {
    match fields.limit()? {
        Some(Limit {
            mode: LimitMode::NegTotal,
            ..
        }) => Err("limitNegTotal".into()),
        limit => Ok(limit),
    }
}

impl PerStatTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            actor: fields.actor("actor")?,
            stats: required(fields.stats()?, "stat")?,
            div: fields.number("div")?,
            div_var: fields.name("divVar", VarId::from_pob)?,
            limit: upper_limit(fields)?,
            base: fields.number("base")?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("PerStat");
        fields.actor("actor", self.actor);
        fields.stats(&self.stats);
        fields.number("div", self.div.as_ref());
        fields.name("divVar", self.div_var.as_ref().map(VarId::pob_name));
        fields.limit(self.limit.as_ref());
        fields.number("base", self.base.as_ref());
        fields.finish()
    }
}

impl PercentStatTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            actor: fields.actor("actor")?,
            stats: required(fields.stats()?, "stat")?,
            percent: fields.amount("percent", "percentVar")?,
            floor: fields.switch("floor")?,
            limit: upper_limit(fields)?,
            base: fields.number("base")?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("PercentStat");
        fields.actor("actor", self.actor);
        fields.stats(&self.stats);
        fields.amount("percent", "percentVar", self.percent.as_ref());
        fields.switch("floor", self.floor);
        fields.limit(self.limit.as_ref());
        fields.number("base", self.base.as_ref());
        fields.finish()
    }
}

impl StatThresholdTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        let stats = required(fields.stats()?, "stat")?;
        let threshold = match (
            fields.number("threshold")?,
            fields.name("thresholdStat", OutputName::from_pob)?,
        ) {
            (Some(_), Some(_)) => return Err("thresholdStat".into()),
            (Some(x), None) => StatAmount::Value(x),
            (None, Some(stat)) => StatAmount::Stat(stat),
            (None, None) => return Err("threshold".into()),
        };
        Ok(Self {
            stats,
            threshold,
            threshold_percent: fields.amount("thresholdPercent", "thresholdPercentVar")?,
            upper: fields.switch("upper")?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("StatThreshold");
        fields.stats(&self.stats);
        match &self.threshold {
            StatAmount::Value(x) => fields.number("threshold", Some(x)),
            StatAmount::Stat(stat) => fields.name("thresholdStat", Some(stat.pob_name())),
        }
        let percent = self.threshold_percent.as_ref();
        fields.amount("thresholdPercent", "thresholdPercentVar", percent);
        fields.switch("upper", self.upper);
        fields.finish()
    }
}

/// Reads `table` as a payload with `read`, which must use every field.
fn exact<T>(
    table: &LuaTable,
    read: impl FnOnce(&mut Reader) -> Result<T, Misfit>,
) -> Result<T, Misfit> {
    let mut fields = Reader::new(table.clone());
    let payload = read(&mut fields)?;
    fields.finish()?;
    Ok(payload)
}

/// The typed kind for a tag of type `kind`: `None` when the kind has no typed payload, an error
/// naming the first field that does not fit the payload.
pub(super) fn decode(kind: &str, table: &LuaTable) -> Option<Result<TagKind, Misfit>> {
    Some(match kind {
        "Condition" => exact(table, ConditionTag::read).map(TagKind::Condition),
        "ActorCondition" => exact(table, ActorConditionTag::read).map(TagKind::ActorCondition),
        "Multiplier" => exact(table, MultiplierTag::read).map(|t| TagKind::Multiplier(Box::new(t))),
        "MultiplierThreshold" => exact(table, MultiplierThresholdTag::read)
            .map(|t| TagKind::MultiplierThreshold(Box::new(t))),
        "PerStat" => exact(table, PerStatTag::read).map(|t| TagKind::PerStat(Box::new(t))),
        "PercentStat" => {
            exact(table, PercentStatTag::read).map(|t| TagKind::PercentStat(Box::new(t)))
        }
        "StatThreshold" => {
            exact(table, StatThresholdTag::read).map(|t| TagKind::StatThreshold(Box::new(t)))
        }
        "SkillType" => exact(table, SkillTypeTag::read).map(TagKind::SkillType),
        "SkillName" => exact(table, SkillNameTag::read).map(TagKind::SkillName),
        "SkillId" => exact(table, SkillIdTag::read).map(TagKind::SkillId),
        "SkillPart" => {
            exact(table, |t| AnyOfTag::read(t, &SKILL_PART, index)).map(TagKind::SkillPart)
        }
        "SlotName" => exact(table, |t| AnyOfTag::read(t, &SLOT_NAME, name)).map(TagKind::SlotName),
        "GemTag" => exact(table, |t| AnyOfTag::read(t, &GEM_TAG, name)).map(TagKind::GemTag),
        "MonsterTag" => {
            exact(table, |t| AnyOfTag::read(t, &MONSTER_TAG, name)).map(TagKind::MonsterTag)
        }
        "BaseFlag" => exact(table, BaseFlagTag::read).map(TagKind::BaseFlag),
        "ModFlagOr" => exact(table, ModFlagOrTag::read).map(TagKind::ModFlagOr),
        "KeywordFlagAnd" => exact(table, KeywordFlagAndTag::read).map(TagKind::KeywordFlagAnd),
        "Limit" => exact(table, LimitTag::read).map(TagKind::Limit),
        "DistanceRamp" => exact(table, DistanceRampTag::read).map(TagKind::DistanceRamp),
        "SocketedIn" => exact(table, SocketedInTag::read).map(|t| TagKind::SocketedIn(Box::new(t))),
        "ItemCondition" => {
            exact(table, ItemConditionTag::read).map(|t| TagKind::ItemCondition(Box::new(t)))
        }
        "Global" => exact(table, |_| Ok(())).map(|()| TagKind::Global),
        "GlobalEffect" => {
            exact(table, GlobalEffectTag::read).map(|t| TagKind::GlobalEffect(Box::new(t)))
        }
        "IgnoreCond" => exact(table, |_| Ok(())).map(|()| TagKind::IgnoreCond),
        _ => return None,
    })
}

/// The tag table of a kind, without the shared fields.
pub(super) fn encode(kind: &TagKind) -> LuaTable {
    match kind {
        TagKind::Condition(tag) => tag.write(),
        TagKind::ActorCondition(tag) => tag.write(),
        TagKind::Multiplier(tag) => tag.write(),
        TagKind::MultiplierThreshold(tag) => tag.write(),
        TagKind::PerStat(tag) => tag.write(),
        TagKind::PercentStat(tag) => tag.write(),
        TagKind::StatThreshold(tag) => tag.write(),
        TagKind::SkillType(tag) => tag.write(),
        TagKind::SkillName(tag) => tag.write(),
        TagKind::SkillId(tag) => tag.write(),
        TagKind::SkillPart(tag) => tag.write(&SKILL_PART, index_value),
        TagKind::SlotName(tag) => tag.write(&SLOT_NAME, |s| name_value(s)),
        TagKind::GemTag(tag) => tag.write(&GEM_TAG, |s| name_value(s)),
        TagKind::MonsterTag(tag) => tag.write(&MONSTER_TAG, |s| name_value(s)),
        TagKind::BaseFlag(tag) => tag.write(),
        TagKind::ModFlagOr(tag) => tag.write(),
        TagKind::KeywordFlagAnd(tag) => tag.write(),
        TagKind::Limit(tag) => tag.write(),
        TagKind::DistanceRamp(tag) => tag.write(),
        TagKind::SocketedIn(tag) => tag.write(),
        TagKind::ItemCondition(tag) => tag.write(),
        TagKind::Global => Writer::new("Global").finish(),
        TagKind::GlobalEffect(tag) => tag.write(),
        TagKind::IgnoreCond => Writer::new("IgnoreCond").finish(),
        TagKind::Unknown(raw) => raw.table.clone(),
    }
}

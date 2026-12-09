//! Typed payloads of the tag kinds that M1 evaluates (design note 0001 §2).
//!
//! Each payload models PoB's meaning, not its keys: an either/or pair is one enum, a genuine
//! option is an `Option`, and a switch is a `bool` that PoB writes as `true` or leaves out.

// Behaviour reference: ModStore.lua getActor (lines 73-80), ModStoreClass:EvalMod (Condition
// :742, ActorCondition :773) @ 0ed218c5

use crate::model::tag::TagKind;
use crate::model::tag::fields::{Misfit, Reader, Writer, required};
use crate::model::{LuaTable, VarId};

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

/// `Condition`: the mod applies while a condition holds (any of a list), or, with `neg`, while
/// it does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionTag {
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

impl ConditionTag {
    fn read(fields: &mut Reader) -> Result<Self, Misfit> {
        Ok(Self {
            vars: required(fields.vars()?, "var")?,
            neg: fields.switch("neg")?,
        })
    }

    fn write(&self) -> LuaTable {
        let mut fields = Writer::new("Condition");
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

/// Reads `table` as a payload with `read`, which must use every field.
fn exact<T>(table: &LuaTable, read: fn(&mut Reader) -> Result<T, Misfit>) -> Result<T, Misfit> {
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
        _ => return None,
    })
}

/// The tag table of a kind, without the shared fields.
pub(super) fn encode(kind: &TagKind) -> LuaTable {
    match kind {
        TagKind::Condition(tag) => tag.write(),
        TagKind::ActorCondition(tag) => tag.write(),
        TagKind::Unknown(raw) => raw.table.clone(),
    }
}

//! The party tab's lists, read as PoB's party tab reads them (design note 0036 §3).

mod enemy;
mod formatted;
mod members;
mod text;

use tc_build::{Party, PartyList};

use crate::{CalcError, DiagnosticKind, StageCtx};

pub(crate) use enemy::EnemyList;
pub(crate) use formatted::FlagNames;
pub(crate) use members::{MemberStats, MemberValue};

/// A party list PoB fails to load: its build does not load at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unreadable;

/// The party actor PoB's calculation reads: `env.partyMembers`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PartyMembers {
    pub(crate) member: MemberStats,
}

impl PartyMembers {
    /// The party actor of `party`'s lists, each list in document order.
    pub(crate) fn read(party: &Party) -> Result<Self, Unreadable> {
        let mut members = Self::default();
        for text in party.texts(PartyList::MemberStats) {
            members.member.read(text)?;
        }
        Ok(members)
    }
}

/// A party list or output PoB fails on.
pub(crate) const UNREADABLE: DiagnosticKind = DiagnosticKind::Unsupported {
    mechanic: "party.unreadable",
};

/// `partyMembers.modDB:Flag(nil, name)`.
pub(crate) fn member_flag(ctx: &StageCtx<'_>, name: &str) -> bool {
    ctx.state().party().member.flag(name)
}

/// `partyMembers.output[key]` read as a number; a table there, which PoB raises on, is
/// reported and read as nil.
pub(crate) fn member_number(ctx: &mut StageCtx<'_>, key: &str) -> Result<Option<f64>, CalcError> {
    match ctx.state().party().member.number(key) {
        Ok(number) => Ok(number),
        Err(Unreadable) => ctx.diagnose(UNREADABLE).map(|()| None),
    }
}

#[cfg(test)]
mod tests;

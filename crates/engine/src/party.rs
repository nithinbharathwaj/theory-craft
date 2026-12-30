mod enemy;
mod formatted;
mod members;
mod text;

use tc_build::{Party, PartyList};

use crate::{CalcError, DiagnosticKind, StageCtx};

pub(crate) use enemy::EnemyList;
pub(crate) use formatted::FlagNames;
pub(crate) use members::{MemberStats, MemberValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unreadable;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PartyMembers {
    pub(crate) member: MemberStats,
}

impl PartyMembers {
    pub(crate) fn read(party: &Party) -> Result<Self, Unreadable> {
        let mut members = Self::default();
        for text in party.texts(PartyList::MemberStats) {
            members.member.read(text)?;
        }
        Ok(members)
    }
}

pub(crate) const UNREADABLE: DiagnosticKind = DiagnosticKind::Unsupported {
    mechanic: "party.unreadable",
};

pub(crate) fn member_flag(ctx: &StageCtx<'_>, name: &str) -> bool {
    ctx.state().party().member.flag(name)
}

pub(crate) fn member_number(ctx: &mut StageCtx<'_>, key: &str) -> Result<Option<f64>, CalcError> {
    match ctx.state().party().member.number(key) {
        Ok(number) => Ok(number),
        Err(Unreadable) => ctx.diagnose(UNREADABLE).map(|()| None),
    }
}

#[cfg(test)]
mod tests;

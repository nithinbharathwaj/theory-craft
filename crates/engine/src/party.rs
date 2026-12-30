mod buffs;
mod enemy;
mod formatted;
mod members;
mod text;

use tc_build::{Party, PartyList};

use crate::{CalcError, DiagnosticKind, StageCtx};

pub(crate) use buffs::{AllyBuff, BuffList, BuffType, Group, ReadWith};
pub(crate) use enemy::EnemyList;
pub(crate) use formatted::FlagNames;
pub(crate) use members::{MemberStats, MemberValue};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Unreadable;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PartyMembers {
    pub(crate) member: MemberStats,
    pub(crate) aura: BuffList,
    pub(crate) curse: BuffList,
    pub(crate) warcry: BuffList,
    pub(crate) link: BuffList,
}

impl PartyMembers {
    pub(crate) fn read(party: &Party, with: ReadWith<'_>) -> Result<Self, Unreadable> {
        let mut members = Self::default();
        for import in &party.imports {
            let (list, kind) = match import.list {
                PartyList::MemberStats => {
                    members.member.read(&import.text)?;
                    continue;
                }
                PartyList::EnemyConditions | PartyList::EnemyMods => continue,
                PartyList::Auras => (&mut members.aura, BuffType::Aura),
                PartyList::Curses => (&mut members.curse, BuffType::Curse),
                PartyList::Warcries => (&mut members.warcry, BuffType::Warcry),
                PartyList::Links => (&mut members.link, BuffType::Link),
            };
            list.read(&import.text, kind, with)?;
        }
        Ok(members)
    }

    pub(crate) fn untyped(&self) -> bool {
        [&self.aura, &self.curse, &self.warcry, &self.link]
            .iter()
            .any(|list| list.untyped)
    }
}

pub(crate) const UNREADABLE_MECHANIC: &str = "party.unreadable";

pub(crate) const UNREADABLE: DiagnosticKind = DiagnosticKind::Unsupported {
    mechanic: UNREADABLE_MECHANIC,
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
